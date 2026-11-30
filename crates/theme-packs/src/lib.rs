//! Theme packs: a course theme, colourways, fonts and slide templates in one
//! `.scormcrafttheme` file. See `docs/themes/README.md` for the format.
//!
//! The types and their checks (`pack`) build for WebAssembly, so the studio
//! uses them without the zip reader (`archive`) or the packs shipped in the
//! binary (`builtin`), which are the server's.

#[cfg(feature = "archive")]
pub mod archive;
#[cfg(feature = "builtin")]
pub mod builtin;
pub mod layout;
pub mod pack;
pub mod restyle;

#[cfg(feature = "archive")]
pub use archive::{PackError, Package};
pub use pack::*;
pub use restyle::{pick_button_style, pick_text_style, restyle_slide};
