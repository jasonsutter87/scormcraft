//! One slide held still, as a learner first meets it: the slide with every
//! object in place, and its question or results panel. For a picture of a
//! slide (see `scormcraft-cli`'s `picture`), not for playing.

use std::sync::Arc;

use dioxus::prelude::*;
use scormcraft_core::schema::{Course, SlideKind};
use scormcraft_core::Id;
use scormcraft_player::{Player as Engine, PlayerState};
use scormcraft_render::components::{Env, Reflow, Stage, View};
use scormcraft_render::css::BaseUrl;

use crate::app::{use_ctl, ResultsPanel, PHONE_WIDTH};
use crate::look::look;
use crate::prefs::Prefs;
use crate::quiz::{PlacedQuestions, QuizPanel};
use crate::shell::use_shell;
use crate::skin::SkinView;

/// How `slide_id` of `course` is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StillView {
    Desktop,
    /// A phone held upright. A slide that can't reflow keeps its shape.
    Phone,
}

#[component]
pub fn Still(
    course: Arc<Course>,
    base: String,
    slide_id: Id,
    /// A layer shown over the slide.
    #[props(default)] layer: Option<Id>,
    view: StillView,
    /// Draw it inside the course's skin, the artwork at this scale.
    #[props(default)] skin: Option<f64>,
) -> Element {
    crate::i18n::set(crate::i18n::lang_for(course.metadata.language.as_str()));
    let course = use_hook(move || {
        let mut c = (*course).clone();
        if c.a11y.is_some() {
            scormcraft_a11y::enforce_minimum_text(&mut c);
        }
        Arc::new(c)
    });
    // Opened on this slide, whatever the course locks.
    let engine = {
        let (course, id) = (course.clone(), slide_id.clone());
        move || {
            let position = course.slides().position(|s| s.id() == &id).unwrap_or(0);
            Engine::resume(course, PlayerState { position, ..Default::default() })
        }
    };
    let ctl = use_ctl(engine, base.clone(), course.metadata.language.to_string(), &Prefs::default(), false, None);
    use_context_provider(|| ctl);
    let layout = course.theme.player.clone().unwrap_or_default().resolve();
    use_shell(layout.clone());
    let shown = use_signal(|| View { layers: layer.into_iter().collect(), ..View::default() });
    let drawn = use_signal(|| course.clone());
    use_context_provider(|| Env {
        course: drawn,
        assets: BaseUrl(base.clone()),
        locale: course.metadata.language.to_string(),
        view: shown,
        emit: Callback::new(|_| {}),
        editing: true,
    });
    let slide = course.slides().find(|s| s.id() == &slide_id);
    let phone = view == StillView::Phone && slide.is_some_and(scormcraft_render::flow::reflows);
    if phone {
        use_context_provider(|| Reflow { width: PHONE_WIDTH, min_height: 0.0 });
    }
    let panel = ctl.engine.read().slide_questions().iter().any(|q| phone || q.base.placement.is_none());
    let results = slide.is_some_and(|s| matches!(s.kind, SlideKind::Results { .. }));
    let look = look(&course, &layout);
    let size = course.stage_size;
    let frame = if phone { format!("width:{PHONE_WIDTH}px;height:auto;") } else { format!("width:{}px;height:{}px;", size.width, size.height) };
    if let Some((k, art)) = skin.zip(course.theme.player.as_ref().and_then(|p| p.skin.clone())) {
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let fit = (art.screen.width * k / w).min(art.screen.height * k / h);
        let frame = format!("width:{}px;height:{}px;", art.width * k, art.height * k);
        return rsx! {
            div { class: "scormcraft-player", style: "{look.style}{frame}", "data-scheme": look.scheme, "data-density": look.density,
                SkinView { skin: *art, languages: false, scale: k,
                    div { class: "scormcraft-viewport",
                        div { class: "scormcraft-scaler", style: "width:{w * fit}px;height:{h * fit}px;",
                            div { style: "position:relative;transform:scale({fit});transform-origin:0 0;width:{w}px;height:{h}px;overflow:hidden;",
                                Stage { slide_id: slide_id.clone(), PlacedQuestions {} }
                            }
                        }
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "scormcraft-player", style: "{look.style}{frame}", "data-scheme": look.scheme, "data-density": look.density, "data-phone": "{phone}",
            div { class: if phone { "scormcraft-viewport reflow" } else { "scormcraft-viewport" }, style: "padding:0;",
                Stage { slide_id: slide_id.clone(),
                    if !phone { PlacedQuestions {} }
                }
                if panel { QuizPanel { all: phone } }
                if results { ResultsPanel {} }
            }
        }
    }
}
