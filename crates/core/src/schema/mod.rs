//! The course domain model. Modules are ordered leaf-first; each depends only
//! on the ones above it.

pub mod primitives;
pub mod styling;
pub mod media;

pub use media::*;
pub use primitives::*;
pub use styling::*;
