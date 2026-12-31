//! The course domain model. Modules are ordered leaf-first; each depends only
//! on the ones above it.
//!
//! # Format stability
//!
//! These types *are* the course JSON format: what the server stores (every
//! revision, forever), what the studio edits and what exports will ship. So:
//!
//! - **Wire names are frozen.** Renaming a field or an enum value, or changing
//!   a `rename`/`rename_all`, breaks every stored course. Add new names instead.
//! - **Serde defaults are part of the format.** A document that omits a field
//!   means its default, so changing a default (`passingScore` 80, a slider's
//!   `max` 100, `visible` true, ...) silently changes stored courses.
//! - **Unknown fields are dropped.** Most structs ignore unknown keys, and a
//!   flattened struct (`Slide`, `Block`, `Question`) always does, so an older
//!   build that loads and re-saves a newer document loses the new fields.
//! - **Case is per enum, not global.** Fields are camelCase. Tags and values
//!   vary: slide, block, question and freeform types are kebab-case
//!   (`quiz-pool`, `scroll-panel`), trigger events and actions are camelCase
//!   (`goToSlide`), most plain enums are lowercase, and fills, clip paths
//!   and background layers use a `kind` tag where everything else uses
//!   `type`. Copy the neighbouring enum's convention.
//! - **Units are in the name or the doc comment.** Time is milliseconds
//!   (`duration`, `advanceDelayMs`, timeline `startTime`) except a block's own
//!   `startSec`/`durationSec`, which are seconds. Geometry is stage pixels,
//!   origin top-left; rotation is degrees; opacity is 0..=1.
//! - **Colours may name theme colours.** A [`crate::Color`] is a literal or
//!   exactly `var(--pd-<name>)`, where `<name>` is one of the theme's fixed
//!   colours or a key of `theme.colors.palette`. The renderer defines the
//!   variables on the stage. A new colour form is a format change: older builds
//!   reject a document that uses one. (Added in 1.2.0, with `theme.pack`.)
//! - **Text and buttons may follow a theme style.** `style.preset` names a
//!   `theme.textStyles` or `theme.buttonStyles` id; the style's values are
//!   copied into the block, so it renders the same without it. (Added in
//!   1.3.0.)
//! - **Motion paths can wait for a trigger.** `motionPaths[].onTrigger` makes
//!   a path play only when a `moveAlongPath` action runs it, and the
//!   `motionComplete` event fires when it ends. (Added in 1.4.0.)
//! - **More triggers.** Events `layerStart`, `stateChange`, `nextButton` and
//!   `prevButton`, and `timelineReach.layerId` (a time on a layer's own
//!   timeline); actions `openLightbox` and `restartCourse`; a condition can
//!   compare with another variable (`compareVariableId`) and a trigger can
//!   require object states (`stateConditions`). (Added in 1.5.0.)
//! - **Video guard.** `navigation.videoGuard` (`off`, `mobile`, `always`;
//!   absent means `off`) holds Next and the LMS's completed status until each
//!   video on the slide has been on screen for its own length. (Added in
//!   1.6.0.)
//! - **Saved styles.** `theme.savedStyles` lists the theme styles the author
//!   made, which stay when another design is applied. (Added in 1.7.0.)
//! - **Glossary words in slide text.** `player.glossaryInText` (absent means
//!   true) marks the glossary's words on slides. (Added in 1.7.0.)
//! - **Finer animation.** A timeline entry's `properties` are drawn (they
//!   were stored but ignored), `byParagraph` plays an effect on each paragraph
//!   in turn, and `transition.reverseOnBack` turns a slide's transition round
//!   when the learner goes back. (Added in 1.7.0.)
//! - **Copies of a component with changes of their own.** A component
//!   instance's `changes` replace the words, picture, fill or visibility of
//!   the component's blocks, by block id, in that copy. An id the component
//!   no longer has is ignored. (Added in 1.7.0.)
//! - **Questions in a fixed order.** A question pool's `inOrder` (absent means
//!   false) asks the drawn questions in the pool's order. (Added in 1.7.0.)
//! - **Feedback on a layer.** A question's `feedback` can name layers of its
//!   slide (`correctLayer`, `incorrectLayer`, `tryAgainLayer`), and so can
//!   a choice (`feedbackLayer`), that show in place of the player's message. (Added in 1.8.0.)
//! - **Sequence questions.** A question of type `sequence` lists its `steps`
//!   in the right order; the player shuffles them. (Added in 1.8.0.)
//! - **Charts.** A block of type `chart` draws its `rows`, each with one value
//!   per entry in `series`. (Added in 1.8.0.)
//! - **Works offline.** `player.worksOffline` (absent means false): an export
//!   carries a service worker that keeps the course's files in the learner's
//!   browser. (Added in 1.8.0.)
//! - **Player skins.** `theme.player.skin` plays the slide inside the author's
//!   artwork, with hot zones that work the player and filters for its screen. (Added in 1.9.0.)
//! - **[`SCHEMA_VERSION`] is recorded but not yet acted on.** There is no
//!   upgrade step; see `docs/decisions/0001-course-format-stability.md` for
//!   how one should work before the first incompatible change.

pub mod primitives;
pub mod styling;
pub mod media;
pub mod a11y;
pub mod flow;
pub mod blocks;
pub mod interactions;
pub mod slides;
pub mod player_layout;
pub mod skin;
pub mod course;
mod drawing;
mod drawing_area;
pub use drawing::weight as drawing_weight;
pub mod expand;

pub use a11y::*;
pub use blocks::*;
pub use flow::*;
pub use course::*;
pub use interactions::*;
pub use slides::*;
pub use player_layout::*;
pub use skin::*;
pub use media::*;
pub use primitives::*;
pub use styling::*;
