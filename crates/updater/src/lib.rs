//! SCORMCraft's auto-updater for the desktop app: the signed update manifest,
//! Ed25519 verification, the download (from this project's GitHub releases only)
//! and the per-platform install. No UI and no telemetry: the only requests are
//! the GET of `latest.json` (and its signature) and of the update file.
//!
//! Nothing is installed unless the manifest and the file both verify against a
//! key built into the app; while that key is the placeholder, nothing is.

pub mod host;
pub mod install;
pub mod keys;
pub mod manifest;
pub mod net;
pub mod platform;
pub mod runtime;
pub mod settings;
pub mod verify;
pub mod version;

/// Where the app looks for the newest release.
pub const MANIFEST_URL: &str = "https://github.com/jasonsutter87/scormcraft/releases/latest/download/latest.json";
/// The detached signature of `latest.json` (base64).
pub const MANIFEST_SIG_URL: &str = "https://github.com/jasonsutter87/scormcraft/releases/latest/download/latest.json.sig";
/// Where people download SCORMCraft by hand.
pub const DOWNLOAD_PAGE: &str = "https://tryscormcraft.com/";
