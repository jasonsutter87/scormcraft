//! ONNX Runtime, which runs the models.

use std::sync::OnceLock;

use ort::environment::{Environment, EnvironmentBuilder};

use crate::error::TtsError;

/// ONNX Runtime allows one environment per process, so loads share it.
pub(crate) fn environment() -> Result<&'static Environment, TtsError> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| builder()?.with_name("scormcraft-tts").build().map_err(|e| e.to_string())).as_ref().map_err(|e| TtsError::Engine(e.clone()))
}

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn builder() -> Result<EnvironmentBuilder, String> {
    Ok(ort::init())
}

/// On an Intel Mac it is a library of its own: in the app's `Frameworks`
/// folder, or where `ORT_DYLIB_PATH` says, for a build outside the app.
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn builder() -> Result<EnvironmentBuilder, String> {
    let set = std::env::var_os("ORT_DYLIB_PATH").filter(|p| !p.is_empty()).map(std::path::PathBuf::from);
    let ours = || Some(std::env::current_exe().ok()?.parent()?.parent()?.join("Frameworks/libonnxruntime.dylib"));
    let path = set.or_else(ours).filter(|p| p.is_file()).ok_or("ONNX Runtime isn't here; set ORT_DYLIB_PATH to its library")?;
    ort::init_from(&path).map_err(|e| format!("ONNX Runtime can't be used on this Mac (it needs macOS 13.4 or later): {e}"))
}
