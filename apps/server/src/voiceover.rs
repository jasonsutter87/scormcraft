//! Spoken recordings of a script, made on the server with Kokoro.
//!
//! The model is optional: it is loaded on first use from
//! `Config::kokoro_dir`, and without it these endpoints answer `503`.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::State;
use axum::response::Response;
use scormcraft_api::{GenerateVoiceoverRequest, VoiceInfo, VoiceoverResponse, VoiceoverSentence, VoicesResponse};
use scormcraft_auth::Permission;
use scormcraft_core::{Id, MimeType};
use scormcraft_store::{AssetStore, NewAsset};
use scormcraft_tts::{Kokoro, TtsError};
use tokio::sync::Mutex;

use crate::auth::Authed;
use crate::error::{ApiError, ApiPath as Path, ApiResult, JsonBody};
use crate::{created, tenant_path, AppState};

const NOT_INSTALLED: &str = "Kokoro isn't installed on this server";
/// Words of the script an asset's name is taken from.
const NAME_WORDS: usize = 6;
const NAME_CHARS: usize = 60;

/// The server's speech model, loaded when first needed.
pub struct Voiceover {
    dir: Option<PathBuf>,
    model: Mutex<Option<Arc<Kokoro>>>,
}

impl Voiceover {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, model: Mutex::default() }
    }

    /// The model, loaded on the first call. A failed load isn't kept, so
    /// installing the files fixes it without a restart, and the model is let
    /// go once its files are removed.
    async fn model(&self) -> ApiResult<Arc<Kokoro>> {
        let dir = self.dir.clone().ok_or_else(|| ApiError::Unavailable(NOT_INSTALLED.into()))?;
        let mut kept = self.model.lock().await;
        if !tokio::fs::try_exists(dir.join("model.onnx")).await.unwrap_or(false) {
            *kept = None;
            return Err(ApiError::Unavailable(NOT_INSTALLED.into()));
        }
        if let Some(model) = &*kept {
            return Ok(model.clone());
        }
        let loaded = tokio::task::spawn_blocking(move || Kokoro::load(&dir)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
        let model = Arc::new(loaded.map_err(tts_error)?);
        *kept = Some(model.clone());
        Ok(model)
    }
}

pub async fn voices(State(s): State<AppState>, authed: Authed, Path(tenant): Path<Id>) -> ApiResult<axum::Json<VoicesResponse>> {
    authed.require(&s, &tenant, Permission::ViewCourses).await?;
    let Some(dir) = s.voiceover.dir.clone() else {
        return Ok(axum::Json(VoicesResponse { available: false, voices: Vec::new() }));
    };
    // Only reads the directory; the model itself waits for the first
    // generate.
    let listed = tokio::task::spawn_blocking(move || scormcraft_tts::installed_voices(&dir)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
    let body = match listed {
        Ok(found) => VoicesResponse { available: true, voices: found.into_iter().map(voice_info).collect() },
        // The app's folder for a download nobody has asked for yet.
        Err(TtsError::NotInstalled { .. }) if s.config.desktop => VoicesResponse { available: false, voices: Vec::new() },
        Err(e) => {
            tracing::warn!(error = %e, "Kokoro is configured but unusable");
            VoicesResponse { available: false, voices: Vec::new() }
        }
    };
    Ok(axum::Json(body))
}

pub async fn generate(
    State(s): State<AppState>,
    authed: Authed,
    Path(tenant): Path<Id>,
    JsonBody(req): JsonBody<GenerateVoiceoverRequest>,
) -> ApiResult<Response> {
    authed.require(&s, &tenant, Permission::UploadAssets).await?;
    s.limits.voiceover.take(authed.user.id.as_str())?;
    let model = s.voiceover.model().await?;

    let name = asset_name(&req.text);
    let (text, voice, speed) = (req.text, req.voice, req.speed as f32);
    // Inference is CPU-bound and can take seconds; keep it off the runtime.
    let speech = tokio::task::spawn_blocking(move || model.speak(&text, &voice, speed))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map_err(tts_error)?;

    let wav = speech.to_wav();
    let new = NewAsset { name, mime_type: MimeType::try_from("audio/wav".to_owned()).expect("a valid type"), alt: None, tags: vec!["voiceover".into()] };
    let limit = s.config.max_upload_bytes as u64;
    let mut bytes: &[u8] = &wav;
    let asset = s.assets.create_asset(&tenant, new, &mut bytes, limit, Some(&authed.user.id)).await?;

    let body = VoiceoverResponse {
        src: asset.path.to_string(),
        duration_ms: speech.duration_ms(),
        sentences: speech.sentences.into_iter().map(|x| VoiceoverSentence { text: x.text, start_ms: x.start_ms, end_ms: x.end_ms }).collect(),
        asset,
    };
    created(tenant_path(&tenant, &format!("assets/{}", body.asset.id)), body)
}

fn voice_info(v: scormcraft_tts::VoiceInfo) -> VoiceInfo {
    VoiceInfo { id: v.id, name: v.name, language: v.language, locale: v.locale, gender: v.gender }
}

/// "Voiceover - " and the script's first few words.
fn asset_name(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().take(NAME_WORDS).collect();
    let start: String = words.join(" ").chars().take(NAME_CHARS).collect();
    let start = start.trim_end_matches(|c: char| !c.is_alphanumeric());
    if start.is_empty() {
        "Voiceover".into()
    } else {
        format!("Voiceover - {start}")
    }
}

fn tts_error(e: TtsError) -> ApiError {
    let field = match &e {
        TtsError::EmptyText | TtsError::TextTooLong { .. } => "text",
        TtsError::BadSpeed { .. } => "speed",
        TtsError::UnknownVoice(_) | TtsError::UnsupportedLanguage(_) | TtsError::NeedsEspeak(_) => "voice",
        TtsError::NotInstalled { .. } => return ApiError::Unavailable(NOT_INSTALLED.into()),
        _ => return ApiError::Internal(e.to_string()),
    };
    ApiError::invalid(field, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_an_asset_after_the_first_words() {
        assert_eq!(asset_name("Welcome to the safety course. Please read on."), "Voiceover - Welcome to the safety course. Please");
        assert_eq!(asset_name("Hello!"), "Voiceover - Hello");
        assert_eq!(asset_name("  ...  "), "Voiceover");
    }

    #[test]
    fn names_are_cut_to_length() {
        let name = asset_name(&"abcdefghij ".repeat(10));
        assert!(name.chars().count() <= "Voiceover - ".len() + NAME_CHARS);
    }
}
