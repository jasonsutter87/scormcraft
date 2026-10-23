//! Podium's browser player: loads a course and plays it.
//!
//! The course is `course.json` next to the page (how exports ship), or a
//! same-origin relative path given as `?course=`. Relative media paths
//! resolve against the course file's directory.

mod app;
mod chrome;
mod quiz;

use std::sync::Arc;

use dioxus::prelude::*;
use podium_core::schema::Course;

fn main() {
    dioxus::launch(Root);
}

/// Where to load the course from: `?course=` if it is a safe relative
/// path, else `course.json`.
fn course_url() -> String {
    let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    let param = web_sys::UrlSearchParams::new_with_str(&query).ok().and_then(|p| p.get("course"));
    match param {
        Some(p) if podium_core::is_safe_asset_path(&p) && !p.contains(':') => p,
        _ => "course.json".into(),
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

#[component]
fn Root() -> Element {
    let url = course_url();
    let base = url.rsplit_once('/').map(|(dir, _)| dir.to_owned()).unwrap_or_else(|| ".".into());
    let course = use_resource(move || {
        let url = url.clone();
        async move { load(&url).await.map(Arc::new) }
    });

    rsx! {
        document::Title { "Podium" }
        document::Style { {app::STYLES} }
        match &*course.read_unchecked() {
            None => rsx! { div { class: "podium-message", "Loading course…" } },
            Some(Err(e)) => rsx! { div { class: "podium-message podium-error", role: "alert", "{e}" } },
            Some(Ok(c)) => rsx! { app::Player { course: c.clone(), base: base.clone() } },
        }
    }
}
