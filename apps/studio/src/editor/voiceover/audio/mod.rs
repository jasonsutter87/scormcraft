//! The voiceover's audio: decoding a recording into [`Peaks`](super::peaks::Peaks)
//! and playing it. With Web Audio in the browser (`browser`); in the Mac app
//! decoded in Rust and played by its window (`native`).

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::*;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

/// Offer `text` to the user as a file called `name`.
pub fn save_text(name: &str, mime: &str, text: &str) {
    let (name, mime, bytes) = (name.to_owned(), mime.to_owned(), text.as_bytes().to_vec());
    dioxus::prelude::spawn(async move {
        crate::page::save_file(&name, &mime, bytes).await;
    });
}
