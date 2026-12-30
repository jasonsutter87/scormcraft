//! SCORMCraft's browser player: loads a course and plays it.
//!
//! The course is `course.json` next to the page, or a same-origin relative
//! path given as `?course=` or by the page's `scormcraft-course` meta tag (how
//! exports ship it). Relative media paths resolve against the course file's
//! directory, or the `scormcraft-base` meta tag's folder when the page has one. Inside an LMS it reports to
//! the LMS and resumes the learner: through the LMS's SCORM API, or the
//! xAPI Learning Record Store named in the launch URL. On a SCORMCraft server that
//! an LMS sent the learner to, the page's `scormcraft-progress` meta tag says
//! where the server keeps their place. In a live session `scormcraft-live` says
//! where to connect, and `scormcraft-live-role` as what.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::Course;

fn main() {
    dioxus::launch(Root);
}

fn is_relative(p: &str) -> bool {
    scormcraft_core::is_safe_asset_path(p) && !p.contains(':')
}

/// What the page's `<meta name="...">` says, if it is a safe relative path.
fn meta(name: &str) -> Option<String> {
    let doc = web_sys::window()?.document()?;
    let tag = doc.query_selector(&format!("meta[name=\"{name}\"]")).ok()??;
    tag.get_attribute("content").filter(|p| is_relative(p))
}

/// Where to load the course from: `?course=` if it is a safe relative
/// path, else the page's `scormcraft-course`, else `course.json`.
fn course_url() -> String {
    let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    let param = web_sys::UrlSearchParams::new_with_str(&query).ok().and_then(|p| p.get("course"));
    match param {
        Some(p) if is_relative(&p) => p,
        _ => meta("scormcraft-course").unwrap_or_else(|| "course.json".into()),
    }
}

async fn load(url: &str) -> Result<Course, String> {
    let res = gloo_net::http::Request::get(url).send().await.map_err(|e| format!("could not fetch {url}: {e}"))?;
    if !res.ok() {
        return Err(format!("could not fetch {url}: HTTP {}", res.status()));
    }
    let text = res.text().await.map_err(|e| e.to_string())?;
    Course::from_json(&text).map_err(|e| format!("{url} is not a valid course: {e}"))
}

/// The page takes the course's language, so a screen reader reads it in
/// the right voice, and its title, so the learner's tab says what it is.
fn name_page(course: &Course) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let lang = course.metadata.language.as_str();
    if let Some(root) = doc.document_element() {
        let _ = root.set_attribute("lang", lang);
    }
    if let Some(title) = course.metadata.title.resolve(lang, lang).filter(|t| !t.trim().is_empty()) {
        doc.set_title(title);
    }
}

#[component]
fn Root() -> Element {
    let url = course_url();
    let base = meta("scormcraft-base").or_else(|| url.rsplit_once('/').map(|(dir, _)| dir.to_owned())).unwrap_or_else(|| ".".into());
    let live = use_hook(|| Some(scormcraft_player_ui::LiveStart { url: meta("scormcraft-live")?, role: meta("scormcraft-live-role")?, seed: meta("scormcraft-live-seed").and_then(|s| s.parse().ok()) }));
    // The course, and an xAPI launch with the learner's saved place.
    let course = use_resource(move || {
        let url = url.clone();
        async move {
            let course = load(&url).await.map(Arc::new)?;
            name_page(&course);
            let hosted = match meta("scormcraft-progress") {
                Some(url) => Some(scormcraft_player_ui::hosted_start(url, &course).await?),
                None => None,
            };
            // Unless it was made for xAPI, the address is anyone's to write.
            let xapi = match meta("scormcraft-launch") {
                Some(_) => None,
                None => scormcraft_player_ui::xapi_start(&course).await?,
            };
            Ok::<_, String>((course, xapi, hosted))
        }
    });

    rsx! {
        document::Style { {scormcraft_player_ui::STYLES} }
        match &*course.read_unchecked() {
            None => rsx! { div { class: "scormcraft-message", "Loading course…" } },
            Some(Err(e)) => rsx! { div { class: "scormcraft-message scormcraft-error", role: "alert", "{e}" } },
            Some(Ok((c, xapi, hosted))) => rsx! { scormcraft_player_ui::Player { course: c.clone(), base: base.clone(), lms: true, remember: true, xapi: xapi.clone(), hosted: hosted.clone(), live: live.clone() } },
        }
    }
}
