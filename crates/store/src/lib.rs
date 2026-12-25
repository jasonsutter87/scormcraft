//! Persistence for SCORMCraft.
//!
//! The server talks to storage only through the traits here. The first
//! backend is libSQL ([`Database`]) on a local SQLite file.
//! Media bytes go through [`BlobStore`]; [`LocalBlobStore`] keeps them on disk.
//!
//! Every write is validated with `scormcraft-core` before it is stored, so the
//! database never holds a course the player can't load.

mod approvals;
mod assets;
mod blob;
mod courses;
mod cpu;
mod db;
mod lti;
mod publications;
mod retention;
mod reviews;
mod rows;
mod tenants;
mod usage;
mod themes;
mod users;

pub use approvals::{ApprovalStore, SlideApproval};
pub use assets::{check_kind, AssetStore, Assets, NewAsset};
pub use blob::{BlobReader, BlobStore, LocalBlobStore};
pub use cpu::cpu;
pub use courses::{CourseRecord, CourseStore, CourseSummary, RevisionInfo, SlideIndexEntry};
pub use db::Database;
pub use lti::{
    DueGrade, GradeState, LtiClass, LtiLearner, LtiLogin, LtiPlatform, LtiProgress, LtiServices, LtiSession, LtiStore, NewLtiPlatform, MAX_LTI_PLATFORMS,
};
pub use publications::{NewVersion, Publication, PublicationStore, PublishedCourse};
pub use retention::{RetentionPolicy, RevisionMeta};
pub use reviews::{Author, Comment, CommentCounts, NewComment, NewReviewLink, ReactionTally, ReviewLink, MAX_REACTIONS_PER_COURSE, MAX_REACTIONS_PER_PERSON, ReviewStore};
pub use tenants::{Tenant, TenantStore};
pub use usage::Reservation;
pub use themes::{ThemePackRecord, ThemePackStore, ThemePackVersion, MAX_TENANT_PACKS, MAX_TENANT_PACK_BYTES};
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
