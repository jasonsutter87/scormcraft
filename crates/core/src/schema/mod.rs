//! The course domain model. Modules are ordered leaf-first; each depends only
//! on the ones above it.

pub mod primitives;
pub mod styling;
pub mod media;
pub mod a11y;
pub mod blocks;
pub mod interactions;
pub mod slides;
pub mod course;

pub use a11y::*;
pub use blocks::*;
pub use course::*;
pub use interactions::*;
pub use slides::*;
pub use media::*;
pub use primitives::*;
pub use styling::*;
