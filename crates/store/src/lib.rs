//! Persistence for SCORMCraft.
//!
//! The server talks to storage only through the traits here. The first
//! backend is libSQL ([`Database`]), which runs on a local SQLite file today
//! and on a hosted libSQL server such as Turso by changing only the URL.
//! Media bytes go through [`BlobStore`]; [`LocalBlobStore`] keeps them on disk.
//!
//! Every write is validated with `scormcraft-core` before it is stored, so the
//! database never holds a course the player can't load.

mod assets;
mod blob;
mod courses;
mod db;
mod retention;
mod reviews;
mod rows;
mod tenants;
mod usage;
mod themes;
mod users;

pub use assets::{AssetStore, Assets, NewAsset};
pub use blob::{BlobReader, BlobStore, LocalBlobStore};
pub use courses::{CourseRecord, CourseStore, CourseSummary, RevisionInfo, SlideIndexEntry};
pub use db::Database;
pub use retention::{RetentionPolicy, RevisionMeta};
pub use reviews::{Author, Comment, CommentCounts, NewComment, NewReviewLink, ReviewLink, ReviewStore};
pub use tenants::{Tenant, TenantStore};
pub use usage::Reservation;
pub use themes::{ThemePackRecord, ThemePackStore};
pub use users::{normalize_email, Invitation, Member, Membership, User, UserStore, INVITATION_DAYS};

use scormcraft_core::ValidationErrors;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not found")]
    NotFound,
    /// The caller saved over a revision other than the latest.
    #[error("revision conflict: expected {expected}, current is {current}")]
    Conflict { expected: u64, current: u64 },
    #[error("already exists")]
    AlreadyExists,
    /// An upload went over the size limit, in bytes.
    #[error("larger than {limit} bytes")]
    TooLarge { limit: u64 },
    /// The organisation has used up its storage (`quota` bytes).
    #[error("storage full ({quota} bytes)")]
    StorageFull { quota: u64 },
    /// Every slug offered for a new tenant was taken.
    #[error("no free tenant slug")]
    NoFreeSlug,
    #[error(transparent)]
    Invalid(#[from] ValidationErrors),
    #[error("database error: {0}")]
    Db(#[from] libsql::Error),
    #[error("stored data is corrupt: {0}")]
    Corrupt(String),
    #[error("blob storage error: {0}")]
    Io(#[from] std::io::Error),
    /// Something this build was compiled without.
    #[error("{0}")]
    Unsupported(&'static str),
}

pub type Result<T> = std::result::Result<T, StoreError>;
