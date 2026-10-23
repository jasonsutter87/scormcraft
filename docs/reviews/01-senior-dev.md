# Review 01: senior developer pass

Scope: correctness and maintainability of the non-placeholder crates and apps
as they stand on `quality-pass`. Security-flavoured findings and API shape are
left to the later steps and only noted here.

## What was checked

- Read in full: `crates/edit` (ops, history), `crates/player` (engine, grade,
  route, vars), `crates/store` (all modules), `apps/server` (all modules),
  `crates/auth`, `crates/lectern-import`, `crates/core` validation and the
  integrity checks, `crates/render` (html, css, motion, components),
  `crates/player-ui`, `apps/cli`, `apps/studio` (api, editor shell, outline,
  canvas, toolbar, start of inspector), `apps/player-web`.
- Grepped every non-test `unwrap`/`expect`/`panic!`/indexing site and checked
  that each is guarded by an invariant (validated ids, non-empty lists, a lock
  that was just taken). None reachable from input were found beyond the one
  noted under "Fixed" (empty `ValidationErrors` Display).
- Each fix has a test that fails without it, except the two UI-only fixes
  (quiz selects, canvas nudge key) which have no test harness.

## Fixed

| # | Where | Severity | Issue |
|---|---|---|---|
| 1 | `crates/player/src/engine.rs` `Player::resume` | High | Resuming replaced the freshly drawn quiz-pool draws with the saved state, so a pool slide added after the save had no questions, and a saved `rng` of 0 (serde default) froze the xorshift generator so retries redrew the same questions. Saved draws are kept, missing ones are filled from the fresh draw, and the seed is forced non-zero. |
| 2 | `crates/player/src/engine.rs` `update_status`, `course_rule_holds` | High | A course with `completion.courseRules: []` (logic `all`) or an empty branching route completed the moment it started, because `all` over nothing is true. No rules now means never auto-completed. |
| 3 | `crates/lectern-import/src/lib.rs` `remint_ids` | High | Drop-zone ids are author-chosen names (`"left"`), not UUIDs, and items refer to them by `zone`. The importer re-minted them, so any Lectern drag-drop question failed validation after import. Zones are now skipped like the theme. |
| 4 | `crates/core/src/schema/course.rs` `check_integrity`, `crates/edit/src/ops.rs` `slide_ids`/`all_ids` | High | Question ids were outside the course-wide uniqueness rule, but the engine keys answers by question id. Duplicating a quiz slide in the studio made two slides share one question id, so answering one marked the other answered and graded. `slide_with_fresh_ids` now refreshes the question id, validation rejects duplicates (slide questions and pool questions), and edit ops check them. This tightens validation: a stored course with duplicate question ids is now invalid (Lectern import already re-mints duplicates). |
| 5 | `apps/server/src/auth.rs` `signup` | Medium | The user row was created before the organisation name was validated. A blank or over-long organisation returned 422 but left a user with no tenant, and the email could never sign up again. The name is checked first. |
| 6 | `crates/render/src/components.rs` `BlockView` | Medium | While a block animated, the frame's transform list replaced the block's own `rotate + flip` (flips were dropped for the duration of the animation, then snapped back). The base transform is now shared (`css::base_transform`). |
| 7 | `crates/player-ui/src/quiz.rs` | Medium | Matching and drag-drop selects: going back to "Choose..." kept the previous pick (matching) or stored an empty zone (drag-drop), which graded as a wrong placement instead of "incomplete". The pick is now removed. |
| 8 | `crates/render/src/html.rs` `plain` | Low | Entities were decoded with `&amp;` first, so literal `&lt;` text became `<`. Order fixed, `&nbsp;` handled. |
| 9 | `crates/core/src/validate.rs` `ValidationErrors` Display | Low | `#[error(... .0[0])]` indexed the first issue and panics on the (constructible) empty list. Hand-written Display. |
| 10 | `apps/studio/src/editor/canvas.rs` `canvas_keys` | Low | Arrow-key nudges used one fixed coalescing key, so nudging block A then block B was one undo step. Key now includes the selection. |
| 11 | `crates/render/src/components.rs` `BlockContent` | Low | The marker popover called `use_signal` inside one arm of a `match`. Works today only because a block never changes kind; moved to a `MarkerView` component. |
| 12 | `ARCHITECTURE.md` | Doc | Uniqueness rule now lists questions. |

No wire-format or HTTP shapes changed. The only behavioural contract change is
the stricter validation in #4 and the new 422 `/organization` issue in #5
(previously a 422 from `/name` after the user already existed).

## Deferred

| Where | Severity | Issue / why deferred |
|---|---|---|
| `apps/server/src/auth.rs` `add_member` | Medium | An owner can demote the last owner (themselves included), leaving a tenant nobody can manage. Needs a product decision (block self-demotion? require another owner?). |
| `apps/server/src/auth.rs` `signup` | Low | If tenant creation fails for a non-validation reason after the user is created, an orphan user remains. Needs a transaction spanning user + tenant + membership, which means a store API change. |
| `crates/store/src/courses.rs` `create_course` | Low | Course ids are globally unique including soft-deleted ones, so `AlreadyExists` reveals that an id exists in another tenant. Security step. |
| `apps/server` extractors | Low | `Path<u64>` and `Query` rejections (bad revision, missing `?name=`) return axum's plain-text 400, not an `ErrorBody`. API-design step. |
| `apps/server/src/assets.rs` `delete` | Low | Deleting an asset a course still references is allowed and leaves a broken media path; blob delete failure after the row is gone returns an error for a delete that happened. |
| `crates/store` | Low | One connection behind a mutex serialises every read, including large course documents. Noted in the code already; revisit with a hosted backend. |
| `crates/lectern-import` `drop_broken_triggers` | Low | Finds triggers to drop by matching validator message text (`"refers to unknown"`). A reworded message silently disables the repair. Should become an error code or a structured issue kind. |
| `crates/player-ui/src/app.rs` | Low | `Ctl::send` takes `engine.write()` every 50 ms tick even when nothing changed, which re-renders every component that reads the engine 20 times a second. Needs the tick to check for a change first (an engine API change). |
| `crates/render/src/components.rs` `RangeControl` | Low | Slider/dial show their own `defaultValue`, not the bound variable's current value, so they go stale after resume or a `setVariable` action. |
| `crates/player/src/engine.rs` `tick` | Low | A cue point at time 0 never fires (`time > from`), and a looping timeline drops cues and `timelineReach` triggers crossed in the wrap tick. |
| `crates/player/src/grade.rs` | Low | Matching ignores `incorrectPoints` and divides by `pairs.len()` unguarded (validation requires pairs, so not reachable today). |
| `crates/edit` | Info | `RemoveBlock`/`RemoveSlide` leave triggers that point at the removed ids; the studio's issues bar reports them but the delete is not blocked. |
| `apps/studio` image upload | Info | Asset `dimensions` are never filled by the server, so images insert at 400x300 regardless of the file. The file input is not reset, so choosing the same file twice does nothing. |
| `apps/cli` | Info | `validate` prints FAIL to stdout while `import` prints to stderr. |

## God-function candidates for the refactor step

1. `crates/core/src/schema/course.rs` `check_integrity` (~160 lines): id
   uniqueness, then per-slide reference checks for freeform, timeline, blocks,
   triggers (event, conditions, actions), then branching paths. Splits cleanly
   per concern; the `missing` closure and the per-slide lookup sets are the
   shared state.
2. `crates/render/src/components.rs` `BlockContent` (~200 lines): one match arm
   per block kind with inline rsx. One component per kind.
3. `crates/edit/src/ops.rs` `apply` (~120 lines): one arm per op. Group into
   scene, slide, block and settings helpers.
4. `crates/player/src/engine.rs` `Player::act` (~100 lines) and `Player::tick`
   (~60 lines, cue handling, timeline end, auto-advance in one body).
5. `crates/lectern-import/src/lib.rs` `remint_ids` (nested `walk` and `fix_refs`
   closures with shared maps) and `walk_reshape`/`reshape_question_chrome`.
6. `crates/core/src/schema/interactions.rs` `Question::validate` (~100 lines, one
   arm per question kind).
7. `apps/studio/src/editor/inspector.rs` `KindPanel` (~160 lines),
   `QuestionPanel` (~80) and `AssetPicker` (~70).
8. `apps/studio/src/editor/outline.rs` `Outline` and `SlideRow`
   (~150 lines of rsx with inline closures), `apps/studio/src/editor/canvas.rs`
   `Canvas` (~125 lines), `apps/studio/src/library.rs` `LibraryPage` (~120).
9. `crates/player-ui/src/quiz.rs` `QuestionView` (state for every question
   kind in one component) and `crates/player-ui/src/app.rs` `Player`.
10. `crates/render/src/css.rs` `block_box` (~100 lines of independent optional
    properties).
11. `crates/store/src/assets.rs` `create_asset` (validate, build, write blob,
    insert, clean up on failure).

## Tests added

- `resume_keeps_saved_draws_and_draws_for_new_pool_slides`
- `course_with_no_completion_rules_never_completes_by_itself`
- `keeps_named_drop_zone_ids` (lectern-import)
- `question_ids_are_unique_across_slides_and_pools` (core)
- `display_survives_an_empty_list` (core)
- `duplicating_a_quiz_slide_gives_the_copy_its_own_question_id` (edit)
- `signup_with_a_blank_organization_does_not_burn_the_email` (server)
- `plain_text` extended for double decoding; `block_box_paints_defaults_and_transforms` extended for `base_transform`

## Missing tests worth writing

- Store: concurrent `update_course` conflict, soft-delete then recreate, tenant isolation of `get_revision`.
- Server: CSRF header enforced on cookie writes, role escalation in `add_member`, upload of a disallowed media type.
- Player: `Prev` after a trigger-driven `goToSlide`, `lockNavigation` across a `slideEnd` trigger, `Retry` on a branching route.
- Studio: none of the editor has tests; the pure helpers in `canvas.rs` (`moved`, `resized`, `handle_style`) are easy first targets.
