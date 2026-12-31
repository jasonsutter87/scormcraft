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
use tokio::sync::Mutex;

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult};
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
    loaded: Mutex<Option<Loaded>>,
}

impl Listener {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, loaded: Mutex::default() }
    }

    /// The best model there is: looked for each time, since one can be
    /// downloaded or removed while the app runs.
    fn found(&self) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        [dir.clone(), dir.join("small"), dir.join("base")].into_iter().find(|d| can_listen(d))
    }

    async fn hear(self: &Arc<Self>, pcm: Vec<f32>, language: Option<String>, last: bool) -> ApiResult<scormcraft_tts::Heard> {
        let mut loaded = self.loaded.lock().await;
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
        let heard = blocking(move || used.listen(&pcm, language.as_deref(), last)).await;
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
    let pcm = body.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect();
    let heard = s.listener.hear(pcm, how.language, how.last).await?;
    let lines = heard.lines.into_iter().map(|l| VoiceoverSentence { text: l.text, start_ms: l.start_ms, end_ms: l.end_ms }).collect();
    Ok(Json(ListenResponse { lines, until_ms: heard.until_ms }))
}
