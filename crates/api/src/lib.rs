//! Request and response bodies for SCORMCraft's HTTP API, shared by the server
//! and its clients (studio, CLI). Depends only on `scormcraft-core`, so it builds
//! for WebAssembly.

use scormcraft_core::review::{ApprovalStatus, Reaction};
use scormcraft_core::schema::{Asset, Course};
use scormcraft_core::{Id, Issue, Timestamp};
use serde::{Deserialize, Serialize};

pub use scormcraft_core::access::Role;

/// Header the server requires on cookie-authenticated writes, as CSRF
/// protection. Browsers won't add it cross-site without a CORS preflight.
/// On a save made together with others: which of everyone's edits it has, as
/// `scormcraft_live::Position` writes it.
pub const LIVE_HEADER: &str = "x-scormcraft-live";
pub const CSRF_HEADER: &str = "x-scormcraft-csrf";
/// Name of the HttpOnly session cookie set for browser clients.
pub const SESSION_COOKIE: &str = "scormcraft_session";
/// Version prefix of every route. A breaking change ships as `/api/v2`
/// alongside it; see `docs/reviews/04-api-architect.md`.
pub const API_PREFIX: &str = "/api/v1";
/// Response header carrying the id that appears in the server's logs for the
/// request. Quote it when reporting a problem.
pub const REQUEST_ID_HEADER: &str = "x-request-id";
/// On an export for another tool: what it couldn't carry over, as a JSON list of texts.
pub const EXPORT_NOTES_HEADER: &str = "x-scormcraft-export-notes";

/// Default and largest page size of list endpoints.
pub const DEFAULT_PAGE_SIZE: usize = 50;
pub const MAX_PAGE_SIZE: usize = 200;

/// One page of a list endpoint. Pass `next_cursor` back as `?cursor=` for the
/// next page; `None` means this was the last. Cursors are opaque.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

// ---------------------------------------------------------------------------
// Auth
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignupRequest {
    pub email: String,
    pub password: String,
    pub name: String,
    /// Name of the organisation (tenant) to create; the user becomes owner.
    pub organization: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

/// The signed-in person's change to their own account. A field left out
/// stays as it is; a new email needs the current password.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccountRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_password: Option<String>,
}

/// A new password for the signed-in person, given their current one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub id: Id,
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantInfo {
    pub id: Id,
    pub name: String,
    pub slug: String,
    pub role: Role,
    /// An admin has turned your access to this organisation off: its
    /// routes answer `403` until they turn it back on.
    #[serde(default)]
    pub suspended: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub user: UserInfo,
    pub tenants: Vec<TenantInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionResponse {
    /// Bearer token for non-browser clients. Browsers also get it as an
    /// HttpOnly cookie.
    pub token: String,
    pub expires_at: Timestamp,
    pub me: Me,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMemberRequest {
    /// The person's email. Someone not yet in the organisation is invited:
    /// they are emailed a link, and join by opening it signed in with this
    /// address, within 30 days. The answer is the same whether or not the
    /// address has an account, so it doesn't reveal who does. Someone
    /// already in has their role changed.
    pub email: String,
    pub role: Role,
}

/// An invitation sent (or sent again, with a new link).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationSent {
    /// The link the invitee opens, for passing on yourself when email isn't
    /// set up. Anyone with it can't join as anyone but the invited address.
    pub link: String,
    /// Whether SCORMCraft emailed it.
    pub emailed: bool,
}

/// Take up an invitation, signed in as its address.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInvitationRequest {
    /// The token from the invitation's link.
    pub token: String,
}

/// The path of an invitation's link in the studio; the token follows a `#`.
pub const INVITE_PATH: &str = "/invite";

/// Someone in the organisation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub user_id: Id,
    pub name: String,
    pub email: String,
    pub role: Role,
    pub since: Timestamp,
    /// Their access is turned off: they stay in the organisation with their
    /// role, but can't use it.
    #[serde(default)]
    pub suspended: bool,
}

/// Turn a member's access off, or back on.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberAccessRequest {
    /// `false` turns their access off, `true` turns it back on.
    pub on: bool,
}

/// An invitation waiting for its email to sign up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationInfo {
    pub email: String,
    pub role: Role,
    pub sent_at: Timestamp,
    /// When it lapses if nobody signs up with the email.
    pub expires_at: Timestamp,
}

/// The organisation's people: members (owners first) and open invitations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MembersInfo {
    pub members: Vec<MemberInfo>,
    pub invitations: Vec<InvitationInfo>,
}

/// Withdraw the invitation to `email`. The email goes in the body, never
/// the URL, so it stays out of logs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelInvitationRequest {
    pub email: String,
}

// ---------------------------------------------------------------------------
// Courses
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseResponse {
    pub id: Id,
    pub revision: u64,
    pub course: Course,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCourseRequest {
    /// The revision this edit was based on. A save over a newer revision
    /// fails with `409 conflict`.
    pub revision: u64,
    pub course: Course,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSummary {
    pub id: Id,
    pub title: String,
    pub revision: u64,
    pub slide_count: u64,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionInfo {
    pub revision: u64,
    pub saved_by: Option<Id>,
    /// The saver's name, while they are still a member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_by_name: Option<String>,
    pub saved_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideEntry {
    pub slide_id: Id,
    pub scene_id: Id,
    pub position: u32,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    pub valid: bool,
    pub issues: Vec<Issue>,
}

pub type AssetInfo = Asset;

/// A course that uses an asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetUser {
    pub id: Id,
    pub title: String,
}

/// The courses and theme packs that use one asset. Assets nothing uses
/// aren't listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetUsage {
    pub asset_id: Id,
    pub courses: Vec<AssetUser>,
    /// Names of the theme packs whose fonts or pictures it is.
    #[serde(default)]
    pub themes: Vec<String>,
}

/// Result of importing a course file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResponse {
    pub course: CourseResponse,
    /// What the importer changed or could not keep, for the person importing.
    pub notes: Vec<String>,
    /// Files the course refers to that were not stored (package files of a type SCORMCraft doesn't keep).
    pub pending_assets: usize,
    /// What the file was: `scormcraft`, `storyline`, `pptx`, or `scorm …` with its version.
    #[serde(default)]
    pub format: String,
}

// ---------------------------------------------------------------------------
// Theme packs
// ---------------------------------------------------------------------------

/// A theme pack stored for an organisation. Its font and media paths point
/// at the organisation's uploaded assets (`media/<id>.woff2`), so a course
/// that copies them can load them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePackResponse {
    pub pack: scormcraft_theme_packs::ThemePack,
    /// Shipped with SCORMCraft. An organisation may delete a built-in pack, or replace
    /// it by importing a pack with its id.
    pub builtin: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// ---------------------------------------------------------------------------
// Voiceover
// ---------------------------------------------------------------------------

/// A voice the server can speak with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    /// What to send as `voice` when generating, such as `af_heart`.
    pub id: String,
    pub name: String,
    /// English name of the language, such as "American English".
    pub language: String,
    /// BCP 47 tag of the language, such as `en-US`.
    pub locale: String,
    /// `female` or `male`.
    pub gender: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicesResponse {
    /// False when the server has no speech model; `voices` is then empty.
    pub available: bool,
    pub voices: Vec<VoiceInfo>,
}

fn one() -> f64 {
    1.0
}

/// Ask for a spoken recording of `text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateVoiceoverRequest {
    /// The script, up to 50 000 characters.
    pub text: String,
    /// A voice `id` from the voices list.
    pub voice: String,
    /// 0.5 to 2.0; 1.0 (the default) is normal speed.
    #[serde(default = "one")]
    pub speed: f64,
}

/// When one sentence is heard in the recording, in ms from its start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceoverSentence {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// A generated recording, stored as an asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceoverResponse {
    pub asset: AssetInfo,
    /// The asset's bundle path, ready to use as a slide audio source.
    pub src: String,
    pub duration_ms: u64,
    /// One entry per sentence, in order: the subtitles.
    pub sentences: Vec<VoiceoverSentence>,
}

/// Whether the server can write down what is said in a recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenInfo {
    pub available: bool,
}

/// Samples a second in the sound sent to be listened to: 16-bit, one channel.
pub const LISTEN_RATE: u32 = 16_000;
/// Most seconds of sound in one request. A longer recording is sent in parts.
pub const LISTEN_SECONDS: u32 = 30;

/// What was heard in one part of a recording, in ms from the part's start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenResponse {
    pub lines: Vec<VoiceoverSentence>,
    /// How far it got: the next part starts here.
    pub until_ms: u64,
}

// ---------------------------------------------------------------------------
// Review
// ---------------------------------------------------------------------------

/// Where anyone takes a course shared by link: this, the token, then `/`.
pub const PLAY_PATH: &str = "/play/";

/// The page a course's JavaScript runs in while the studio previews it
/// (`scormcraft_core::SCRIPT_FRAME`).
pub const SCRIPT_FRAME_PATH: &str = "/script-frame";
/// Where a learner types the code of a live session.
pub const JOIN_PATH: &str = "/join";

/// A live session, as whoever started it is told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    /// What learners type at [`JOIN_PATH`].
    pub code: String,
    /// The learners' page, relative to the server.
    pub path: String,
    /// The trainer's page. Whoever has this address leads the session.
    pub trainer_path: String,
}

/// Publish a course at its address.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    /// Which saved version; the newest when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicationState {
    /// `None` when the course isn't shared by link.
    pub publication: Option<PublicationInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicationInfo {
    /// The course's page, relative to the server.
    pub path: String,
    /// The version learners see.
    pub revision: u64,
    pub published_at: Timestamp,
    /// The address for a link in an LMS, when the organisation has connected one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lms_url: Option<String>,
}

/// Where an LMS signs people in and opens courses.
pub const LTI_PATH: &str = "/lti/";
/// Where a link in an LMS points: this, then the course's id.
pub const LTI_COURSE_PATH: &str = "/lti/course/";

/// An LMS to register, or what to change it to. All but the name comes from
/// the LMS, and may be left out until it is known.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LtiPlatformRequest {
    /// What people here call it.
    pub name: String,
    #[serde(default)]
    pub issuer: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub deployments: Vec<String>,
    /// Where the LMS signs a person in for a tool.
    #[serde(default)]
    pub login_url: String,
    /// Where the LMS lists its public keys.
    #[serde(default)]
    pub keys_url: String,
    /// Where the LMS lets this server in, to send grades and read class
    /// lists. Courses open without it.
    #[serde(default)]
    pub token_url: String,
    /// Who the LMS says it is there. Empty means `token_url`, as in most.
    #[serde(default)]
    pub token_audience: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LtiPlatformInfo {
    pub id: Id,
    pub created_at: Timestamp,
    #[serde(flatten)]
    pub settings: LtiPlatformRequest,
    /// Whether courses can be opened from it: nothing is left to fill in.
    pub ready: bool,
    /// The addresses the LMS asks for: where it starts a sign-in, where it
    /// sends its answer, and where this server lists its public keys.
    pub tool_login_url: String,
    pub tool_launch_url: String,
    pub tool_keys_url: String,
}

/// A link in an LMS that has opened a course: one class taking it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LtiClassInfo {
    pub id: Id,
    pub course_id: Id,
    pub course_title: String,
    /// The class's name in the LMS, if it sends one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Whether the link has a column in the gradebook.
    pub gradebook: bool,
    /// Whether the LMS shares who is in the class.
    pub class_list: bool,
    /// Learners who opened the course, and who finished it.
    pub started: u64,
    pub finished: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LtiClassLearners {
    #[serde(flatten)]
    pub class: LtiClassInfo,
    pub learners: Vec<LtiLearnerInfo>,
    /// Why the LMS's list isn't in it. `learners` are then only those who
    /// opened the course.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LtiLearnerInfo {
    /// The LMS's id for them.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether they are on the LMS's list now, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrolled: Option<bool>,
    pub started: bool,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
    /// 0 to 100: their best, once they have finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<LtiGradeInfo>,
}

/// Whether the LMS's gradebook has a learner's result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum LtiGradeInfo {
    Sent,
    /// It will be sent, or sent again after `error`.
    Waiting {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Failed { error: String },
}

/// Where a learner stands, as the player on a course opened from an LMS
/// sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnerProgress {
    /// The player's own resume text.
    pub state: String,
    pub completed: bool,
    #[serde(default)]
    pub passed: Option<bool>,
    /// 0 to 100.
    #[serde(default)]
    pub score: Option<f64>,
}

/// Where a reviewer opens a review link: this, then the token.
pub const REVIEW_PATH: &str = "/review/";

/// Default and longest life of a review link, in days.
pub const REVIEW_LINK_DAYS: u32 = 30;
pub const MAX_REVIEW_LINK_DAYS: u32 = 365;

/// Share a course for review with one person.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateReviewLinkRequest {
    /// The reviewer's name, shown on their comments.
    pub name: String,
    /// Where the link is emailed, when the server can send email.
    pub email: String,
    /// How long the link works, 1 to 365 days; 30 if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in_days: Option<u32>,
}

/// Renew a link: a new token, and a new expiry from now.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenewReviewLinkRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in_days: Option<u32>,
}

/// A review link, without its token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLinkInfo {
    pub id: Id,
    /// The revision the reviewer sees.
    pub revision: u64,
    pub reviewer_name: String,
    pub reviewer_email: String,
    pub created_by: Id,
    pub created_at: Timestamp,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    /// Neither withdrawn nor expired.
    pub live: bool,
    /// Comments written through the link.
    pub comments: u64,
}

/// A link just made or renewed. The token is never shown again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLinkCreated {
    pub link: ReviewLinkInfo,
    pub token: String,
    /// The reviewer's page, relative to the server: [`REVIEW_PATH`] and the token.
    pub path: String,
    /// The link was handed to the server's mailer for the reviewer. False
    /// when the server has no email set up; send it yourself.
    pub emailed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentInfo {
    pub id: Id,
    /// The revision it was written against.
    pub revision: u64,
    /// The slide it is about; absent for the course as a whole.
    pub slide_id: Option<Id>,
    /// Where on the slide it points: fractions of the slide's width and
    /// height from the top-left.
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// The thread's first comment, for a reply.
    pub parent_id: Option<Id>,
    pub author_name: String,
    /// Written through a review link rather than by a member.
    pub from_reviewer: bool,
    /// The review link it came through; members only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_id: Option<Id>,
    pub body: String,
    pub created_at: Timestamp,
    /// On a thread's first comment, when it was resolved.
    pub resolved_at: Option<Timestamp>,
    /// Who reacted and how, one entry per kind of reaction that was given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<ReactionInfo>,
}

/// One kind of reaction on a comment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReactionInfo {
    pub reaction: Reaction,
    pub count: u64,
    /// The caller gave this one.
    pub mine: bool,
}

/// Add or take back a reaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetReactionRequest {
    pub reaction: Reaction,
    pub on: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCommentRequest {
    /// Up to 5 000 characters.
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_id: Option<Id>,
    /// A pin, as fractions of the slide; both or neither, and only with `slideId`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Reply to this thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Id>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetResolvedRequest {
    pub resolved: bool,
}

/// A course's comment counts for the signed-in member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentCountsInfo {
    pub course_id: Id,
    /// Threads not yet resolved.
    pub open: u64,
    /// Comments by others since the member last opened the course's comments.
    pub unseen: u64,
}

/// How many slides are in each state. `total` is every slide of the course.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalSummary {
    pub total: u64,
    pub draft: u64,
    pub in_review: u64,
    pub approved: u64,
    pub changes_requested: u64,
}

/// One slide's approval, as it stands now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideApprovalInfo {
    pub slide_id: Id,
    pub name: String,
    pub status: ApprovalStatus,
    /// The slide was approved, then edited, so it is back in review.
    pub reset_by_edit: bool,
    /// Who set the status, and when; absent for a draft nobody has touched.
    pub set_by: Option<String>,
    pub set_at: Option<Timestamp>,
}

/// A course's slides in review order, and the totals for its progress bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseApprovals {
    pub slides: Vec<SlideApprovalInfo>,
    pub summary: ApprovalSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetApprovalRequest {
    pub status: ApprovalStatus,
    /// The revision being looked at. If the slide has changed since, the
    /// status is refused (409): it would be about a slide nobody looked at.
    pub revision: u64,
}

/// A course that has something waiting on review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewQueueItem {
    pub course_id: Id,
    pub title: String,
    pub summary: ApprovalSummary,
    /// Comment threads not yet resolved.
    pub open_threads: u64,
}

/// What changed in one slide between two revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideChangeKind {
    Added,
    Removed,
    Changed,
    Moved,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideChange {
    pub slide_id: Id,
    /// Its name in the later revision (the earlier one for a removed slide).
    pub name: String,
    pub change: SlideChangeKind,
    /// For a changed slide: which of its settings differ, by field name.
    pub fields: Vec<String>,
}

/// Two revisions of a course, compared slide by slide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionDiff {
    pub from: u64,
    pub to: u64,
    /// Which course-level settings (title, language, theme...) differ.
    pub course_fields: Vec<String>,
    pub slides: Vec<SlideChange>,
    /// Slides that are the same in both.
    pub unchanged: u64,
}

/// What a reviewer's page needs: the course as shared, and who they are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSession {
    pub reviewer_name: String,
    pub organization: String,
    /// The member who shared it.
    pub shared_by: String,
    pub revision: u64,
    pub expires_at: Timestamp,
    pub course: Course,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// The `error` codes the server emits. Clients should branch on these, never
/// on `message`. The OpenAPI document lists the same set, and a test keeps
/// the two equal.
pub mod error_code {
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const INVALID_CREDENTIALS: &str = "invalid_credentials";
    pub const FORBIDDEN: &str = "forbidden";
    pub const CSRF_REQUIRED: &str = "csrf_required";
    pub const NOT_FOUND: &str = "not_found";
    pub const METHOD_NOT_ALLOWED: &str = "method_not_allowed";
    pub const CONFLICT: &str = "conflict";
    pub const ALREADY_EXISTS: &str = "already_exists";
    /// `409`; something still uses what was to be deleted.
    pub const IN_USE: &str = "in_use";
    pub const MALFORMED: &str = "malformed";
    pub const PAYLOAD_TOO_LARGE: &str = "payload_too_large";
    pub const UNSUPPORTED_MEDIA_TYPE: &str = "unsupported_media_type";
    pub const INVALID: &str = "invalid";
    /// `429`; the `Retry-After` header says how many seconds to wait.
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const INTERNAL: &str = "internal";
    /// `403`; this server's sign-up is closed: people join by invitation.
    pub const SIGNUP_CLOSED: &str = "signup_closed";
    /// `507`; the organisation has used up its storage.
    pub const STORAGE_FULL: &str = "storage_full";
    /// `503`; an optional part of the server, such as speech, isn't set up.
    pub const UNAVAILABLE: &str = "unavailable";

    pub const ALL: &[&str] = &[
        UNAUTHORIZED,
        INVALID_CREDENTIALS,
        FORBIDDEN,
        CSRF_REQUIRED,
        NOT_FOUND,
        METHOD_NOT_ALLOWED,
        CONFLICT,
        ALREADY_EXISTS,
        IN_USE,
        MALFORMED,
        PAYLOAD_TOO_LARGE,
        UNSUPPORTED_MEDIA_TYPE,
        INVALID,
        RATE_LIMITED,
        INTERNAL,
        SIGNUP_CLOSED,
        STORAGE_FULL,
        UNAVAILABLE,
    ];
}

/// Body of every non-2xx response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    /// Stable machine-readable code, one of [`error_code::ALL`].
    pub error: String,
    pub message: String,
    /// Validation issues, for `invalid`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
    /// The latest revision, for `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<u64>,
    /// What an importer changed before it gave up, for a failed import. They
    /// usually explain the `issues`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}
