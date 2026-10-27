//! What the studio reads from and does to its page beyond rendering it:
//! the window's size, where elements are drawn, selecting a field's text,
//! the clipboard, saving a file, reloading, leaving for another site.
//!
//! In the browser it is the DOM (`browser`); in the Mac app, the helpers
//! the app installs in its windows and native dialogs (`native`).

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::*;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

/// An element's box in client pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Deserialize)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.left && x <= self.right() && y >= self.top && y <= self.bottom()
    }
}

/// An element found by [`boxes`]: one attribute's value and its box.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Found {
    pub value: Option<String>,
    pub rect: Rect,
}
