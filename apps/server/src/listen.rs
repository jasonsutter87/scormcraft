//! What is said in a recording and when, for subtitles, with Whisper.
//!
//! The studio sends a recording in parts of up to 30 seconds and asks for the
//! next once it has the last, so it can show progress and stop. Nothing is
//! kept. The model is loaded when first needed from `Config::whisper_dir`,
//! and let go when nobody has used it for a while: it takes much memory.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::Json;
use scormcraft_api::{ListenInfo, ListenResponse, VoiceoverSentence, LISTEN_RATE, LISTEN_SECONDS};
use scormcraft_auth::Permission;
use scormcraft_core::Id;
use scormcraft_tts::{can_listen, Whisper};
use serde::Deserialize;
use tokio::sync::{Mutex, OwnedMutexGuard};

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult};
use crate::limit::ListenPlace;
use crate::AppState;

/// A part of a recording: 16-bit samples.
pub const MAX_BODY: usize = (LISTEN_RATE * LISTEN_SECONDS * 2) as usize;
const NOT_INSTALLED: &str = "This server can't make subtitles from a recording: it has no Whisper model";
/// How long an unused model stays loaded.
const IDLE: Duration = Duration::from_secs(120);

struct Loaded {
    dir: PathBuf,
    model: Arc<Whisper>,
    used: Instant,
}

pub struct Listener {
    dir: Option<PathBuf>,
    /// Held while listening, so that requests wait here, where one whose
    /// author left goes away, and not on a thread each.
    loaded: Arc<Mutex<Option<Loaded>>>,
}

impl Listener {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, loaded: Arc::default() }
    }

    /// The best model there is: looked for each time, since one can be
    /// downloaded or removed while the app runs.
    fn found(&self) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        [dir.clone(), dir.join("small"), dir.join("base")].into_iter().find(|d| can_listen(d))
    }

    async fn hear(self: &Arc<Self>, sound: Bytes, language: Option<String>, last: bool, place: ListenPlace) -> ApiResult<scormcraft_tts::Heard> {
        let loaded = self.loaded.clone().lock_owned().await;
        // On a task of its own: one that has begun can't be stopped, so if its
        // author leaves now, the next must still wait for it to end. Else each
        // who left would leave a model running beside the others'.
        let this = self.clone();
        tokio::spawn(async move {
            let _place = place;
            this.hear_now(loaded, sound, language, last).await
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
    }

    async fn hear_now(self: &Arc<Self>, mut loaded: OwnedMutexGuard<Option<Loaded>>, sound: Bytes, language: Option<String>, last: bool) -> ApiResult<scormcraft_tts::Heard> {
        let Some(dir) = self.found() else {
            *loaded = None;
            return Err(ApiError::Unavailable(NOT_INSTALLED.into()));
        };
        let model = match loaded.take().filter(|l| l.dir == dir) {
            Some(l) => l.model,
            None => {
                let dir = dir.clone();
                blocking(move || Whisper::load(&dir)).await?.into()
            }
        };
        let used = model.clone();
        let heard = blocking(move || {
            let pcm: Vec<f32> = sound.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect();
            used.listen(&pcm, language.as_deref(), last)
        })
        .await;
        *loaded = Some(Loaded { dir, model, used: Instant::now() });
        drop(loaded);
        let this = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(IDLE).await;
            let mut loaded = this.loaded.lock().await;
            if loaded.as_ref().is_some_and(|l| l.used.elapsed() >= IDLE) {
                *loaded = None;
            }
        });
        heard
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, scormcraft_tts::TtsError> + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError::Internal(e.to_string()))?.map_err(|e| ApiError::Internal(e.to_string()))
}

pub async fn info(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>) -> ApiResult<Json<ListenInfo>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    Ok(Json(ListenInfo { available: s.listener.found().is_some() }))
}

#[derive(Deserialize)]
pub struct How {
    /// The language spoken, such as `en` or `pt-BR`. Found out if left out.
    language: Option<String>,
    /// Nothing comes after this part.
    #[serde(default)]
    last: bool,
}

/// Write down what is said in a part of a recording: 16-bit little-endian
/// samples, one channel, [`LISTEN_RATE`] a second.
pub async fn listen(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>, Query(how): Query<How>, body: Bytes) -> ApiResult<Json<ListenResponse>> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    if body.is_empty() || !body.len().is_multiple_of(2) {
        return Err(ApiError::invalid("body", "send 16-bit samples"));
    }
    s.limits.listen.take(authed.user.id.as_str())?;
    let place = s.limits.listen_place(authed.user.id.as_str(), tenant.as_str())?;
    let heard = s.listener.hear(body, how.language, how.last, place).await?;
    let lines = heard.lines.into_iter().map(|l| VoiceoverSentence { text: l.text, start_ms: l.start_ms, end_ms: l.end_ms }).collect();
    Ok(Json(ListenResponse { lines, until_ms: heard.until_ms }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_who_leaves_waiting_gives_the_place_back() {
        let limits = crate::limit::Limiters::new(&crate::limit::Limits::default());
        let listener = Arc::new(Listener::new(None));
        let held = listener.loaded.clone().lock_owned().await;
        let place = limits.listen_place("a", "t").unwrap();
        let waiting = listener.hear(Bytes::from_static(&[0, 0]), None, true, place);
        assert!(tokio::time::timeout(Duration::from_millis(20), waiting).await.is_err());
        let two = (limits.listen_place("a", "t").unwrap(), limits.listen_place("a", "t").unwrap());
        assert!(matches!(limits.listen_place("a", "t"), Err(ApiError::RateLimited { .. })), "two at a time for one author");
        assert!(limits.listen_place("b", "t").is_ok(), "others still have theirs");
        let many: Vec<_> = ["c", "d", "e"].iter().flat_map(|u| [limits.listen_place(u, "t"), limits.listen_place(u, "t")]).collect();
        assert!(many.iter().all(Result::is_ok) && limits.listen_place("f", "t").is_err(), "eight at a time for an organisation");
        assert!(limits.listen_place("f", "other").is_ok(), "another still has its own");
        drop((held, two));
    }
}
