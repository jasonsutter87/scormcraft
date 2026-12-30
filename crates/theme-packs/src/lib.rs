//! Theme packs: a course theme, colourways, fonts and slide templates in one
//! `.scormcrafttheme` file. See `docs/themes/README.md` for the format.
//!
//! Everything builds for WebAssembly. The studio uses the types and their
//! checks (`pack`) and writes zips (`archive`); the packs shipped in the
//! binary (`builtin`) are the server's.

#[cfg(feature = "archive")]
pub mod archive;
#[cfg(feature = "builtin")]
pub mod builtin;
pub mod layout;
pub mod pack;
pub mod restyle;
pub mod skin;

#[cfg(feature = "archive")]
pub use archive::{PackError, Package};
pub use pack::*;
pub use restyle::{keep_saved_styles, pick_button_style, pick_text_style, restyle_slide};
