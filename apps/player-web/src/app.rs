//! The running player: owns the engine, drives its clock, routes learner
//! input to it, and carries out its effects.

use std::sync::Arc;

use dioxus::prelude::*;
use podium_core::schema::{Course, FeedbackStyle, LocalizedString};
use podium_core::Id;
use podium_player::{Effect, Input, Player as Engine, Refusal};
use podium_render::components::{BlockEvent, Env, Stage, View};
use podium_render::css::BaseUrl;

use crate::chrome::{Chrome, Menu};
use crate::quiz::QuizPanel;

pub const STYLES: &str = include_str!("player.css");

/// How often the engine's clock advances.
const TICK_MS: u32 = 50;

/// A transient message for the learner.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub text: String,
    pub style: FeedbackStyle,
}

/// Shared, reactive handle the player's child components use.
#[derive(Clone, Copy)]
pub struct Ctl {
    pub engine: Signal<Engine>,
    pub view: Signal<View>,
    pub toast: Signal<Option<Toast>>,
    pub last_grade: Signal<Option<(Id, podium_player::Grade)>>,
    pub locale: Signal<String>,
    /// Base URL that relative media paths resolve against.
    pub base: Signal<String>,
}

impl Ctl {
    pub fn send(mut self, input: Input) {
        let effects = self.engine.write().handle(input);
        self.sync();
        for e in effects {
            self.apply(e);
        }
    }

    fn sync(mut self) {
        let e = self.engine.read();
        let s = e.state();
        let next = View {
            slide_ms: s.slide_ms,
            layer_ms: s.layer_ms.clone(),
            states: s.block_states.clone(),
            classes: s.classes.clone(),
            layers: s.layers.clone(),
        };
        drop(e);
        if *self.view.peek() != next {
            self.view.set(next);
        }
    }

    pub fn text(&self, s: &LocalizedString) -> String {
        let e = self.engine.read();
        let fallback = e.course().metadata.language.as_str().to_owned();
        s.resolve(&self.locale.read(), &fallback).unwrap_or_default().to_owned()
    }

    fn apply(mut self, effect: Effect) {
        match effect {
            Effect::SlideEntered { .. } => {
                self.last_grade.set(None);
                self.toast.set(None);
            }
            Effect::PlayMedia { block_id } => media(&block_id, "play"),
            Effect::PauseMedia { block_id } => media(&block_id, "pause"),
            Effect::PlayAudio { src } => {
                use podium_render::css::Assets;
                let url = BaseUrl(self.base.read().clone()).url(&src);
                let quoted = serde_json::to_string(&url).unwrap_or_default();
                document::eval(&format!("new Audio({quoted}).play()"));
            }
            Effect::OpenUrl { url, new_tab } => {
                if let Some(w) = web_sys::window() {
                    let target = if new_tab { "_blank" } else { "_self" };
                    let _ = w.open_with_url_and_target_and_features(&url, target, "noopener,noreferrer");
                }
            }
            Effect::Feedback { message, style } => {
                let text = self.text(&message);
                self.toast.set(Some(Toast { text, style }));
            }
            Effect::Graded { id, grade, .. } => self.last_grade.set(Some((id, grade))),
            Effect::AnswerRejected { incomplete, .. } => self.toast.set(Some(Toast {
                text: if incomplete { "Please answer before submitting.".into() } else { "That answer can't be accepted.".into() },
                style: FeedbackStyle::Info,
            })),
            Effect::Refused { reason } => {
                let text = match reason {
                    Refusal::SlideIncomplete => "Finish this slide to continue.",
                    Refusal::Locked => "Navigation is locked for now.",
                    Refusal::NotVisited | Refusal::SceneLocked => "That part of the course isn't available yet.",
                    Refusal::NoAttemptsLeft => "No attempts left for this question.",
                    _ => return,
                };
                self.toast.set(Some(Toast { text: text.into(), style: FeedbackStyle::Info }));
            }
            Effect::Status { completed, passed, score } => {
                tracing_status(completed, passed, score);
            }
            _ => {}
        }
    }
}

/// Play or pause the media element inside a block. Ids are validated
/// UUIDs, so they are safe in a selector.
fn media(block: &Id, verb: &str) {
    document::eval(&format!(
        "document.querySelector('[data-id=\"{block}\"] video, [data-id=\"{block}\"] audio')?.{verb}()"
    ));
}

fn tracing_status(completed: bool, passed: Option<bool>, score: Option<f64>) {
    web_sys::console::log_1(&format!("podium: completed={completed} passed={passed:?} score={score:?}").into());
}

fn now_ms() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
}

#[component]
pub fn Player(course: Arc<Course>, base: String) -> Element {
    let seed = (js_sys::Math::random() * u32::MAX as f64) as u64;
    let engine = use_signal(|| Engine::new(course.clone(), seed));
    let view = use_signal(View::default);
    let locale = use_signal(|| course.metadata.language.to_string());
    let base_url = use_signal(|| base.clone());
    let ctl = Ctl { engine, view, toast: use_signal(|| None), last_grade: use_signal(|| None), locale, base: base_url };
    let mut menu_open = use_signal(|| false);
    let mut scale = use_signal(|| 1.0f64);

    let emit = Callback::new(move |e: BlockEvent| {
        ctl.send(match e {
            BlockEvent::Click(block_id) => Input::Click { block_id },
            BlockEvent::Hover(block_id) => Input::Hover { block_id },
            BlockEvent::MediaEnded(block_id) => Input::MediaEnded { block_id },
            BlockEvent::Input { variable, value } => Input::SetVariable { variable_id: variable, value },
        })
    });
    let course_signal = use_signal(|| course.clone());
    use_context_provider(|| Env {
        course: course_signal,
        assets: BaseUrl(base.clone()),
        locale: locale(),
        view,
        emit,
        editing: false,
    });
    use_context_provider(|| ctl);

    // Start once, then advance the clock.
    use_hook(move || ctl.send(Input::Start));
    use_future(move || async move {
        let mut last = now_ms();
        loop {
            gloo_timers::future::TimeoutFuture::new(TICK_MS).await;
            let t = now_ms();
            ctl.send(Input::Tick { ms: (t - last).min(1000.0) });
            last = t;
        }
    });

    let stage = course.stage_size;
    let slide_id = engine.read().current_slide().id().clone();
    let has_quiz = !engine.read().slide_questions().is_empty();

    rsx! {
        div {
            class: "podium-player",
            tabindex: "0",
            autofocus: true,
            onkeydown: move |e| match e.key() {
                Key::ArrowRight => ctl.send(Input::Next),
                Key::ArrowLeft => ctl.send(Input::Prev),
                Key::Character(c) => ctl.send(Input::KeyPress { key: c }),
                Key::Enter => ctl.send(Input::KeyPress { key: "Enter".into() }),
                _ => {}
            },
            Chrome { on_menu: move |_| menu_open.toggle() }
            div { class: "podium-body",
                if menu_open() {
                    Menu { on_pick: move |_| menu_open.set(false) }
                }
                div {
                    class: "podium-viewport",
                    onresize: move |e| {
                        if let Ok(size) = e.get_content_box_size() {
                            let s = (size.width / stage.width as f64).min(size.height / stage.height as f64);
                            scale.set(s.max(0.1));
                        }
                    },
                    div {
                        class: "podium-scaler",
                        style: "width:{stage.width as f64 * scale()}px;height:{stage.height as f64 * scale()}px;",
                        div {
                            style: "transform:scale({scale()});transform-origin:0 0;width:{stage.width}px;height:{stage.height}px;",
                            Stage { slide_id: slide_id.clone() }
                        }
                    }
                }
            }
            if has_quiz {
                QuizPanel { key: "{slide_id}" }
            }
            ResultsPanel {}
            ToastView {}
        }
    }
}

#[component]
fn ToastView() -> Element {
    let mut ctl = use_context::<Ctl>();
    let Some(t) = ctl.toast.read().clone() else { return rsx! {} };
    let kind = match t.style {
        FeedbackStyle::Success => "success",
        FeedbackStyle::Error => "error",
        FeedbackStyle::Info => "info",
    };
    rsx! {
        div { class: "podium-toast podium-toast-{kind}", role: "status",
            span { "{t.text}" }
            button { r#type: "button", "aria-label": "Dismiss", onclick: move |_| ctl.toast.set(None), "×" }
        }
    }
}

#[component]
fn ResultsPanel() -> Element {
    let ctl = use_context::<Ctl>();
    let engine = ctl.engine.read();
    let podium_core::schema::SlideKind::Results { show_score, show_pass_fail, retry_allowed, max_retries, .. } =
        engine.current_slide().kind.clone()
    else {
        return rsx! {};
    };
    let score = engine.score();
    let passed = engine.state().passed;
    let retries_left = max_retries.saturating_sub(engine.state().retries);
    drop(engine);
    rsx! {
        div { class: "podium-results", role: "region", "aria-label": "Results",
            if show_score {
                if let Some(s) = score {
                    div { class: "podium-score", "{s.round()}%" }
                } else {
                    div { class: "podium-score", "No scored questions" }
                }
            }
            if show_pass_fail {
                match passed {
                    Some(true) => rsx! { div { class: "podium-pass", "Passed" } },
                    Some(false) => rsx! { div { class: "podium-fail", "Not passed" } },
                    None => rsx! {},
                }
            }
            if retry_allowed && retries_left > 0 && passed != Some(true) {
                button { r#type: "button", class: "podium-button", onclick: move |_| ctl.send(Input::Retry),
                    "Retry ({retries_left} left)"
                }
            }
        }
    }
}
