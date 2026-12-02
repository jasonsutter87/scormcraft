# Review 02: archaeologist pass

Question asked of every file: will this still be readable, understandable
and safe to change in 10 to 50 years, by someone with no original authors
and no prototype checkout? Correctness was step 1; splitting functions is
step 3; API shape and security come later.

Survival score: **6.5 / 10**. Verdict: **DURABLE**, with the resume format
(`PlayerState`) FRAGILE until the items under "Before the first export"
are settled.

## What was examined

- Read in full: `crates/core` (types, limits, validate, access, every
  schema module), `crates/store` (all modules and migrations),
  `crates/auth`, `crates/player/src/engine.rs` state, rng and resume,
  `vars.rs`, `route.rs`, the prototype importer's header and repair passes,
  `crates/edit` ops and history, `apps/server` (lib, main, error, assets,
  member management), the studio's `api.rs` and inspector helpers.
- Swept every crate for references that won't age well (prototype paths,
  sprint or phase talk, people, "for now"), for magic numbers, for serde
  attributes (casing, tags, defaults, `deny_unknown_fields`, `flatten`),
  and for string matching across crate boundaries.
- Checked readers: which stored fields any surface actually reads
  (`PlayerConfig`, results-slide fields, `schemaVersion`).
- Compared the prototype fixtures against the prototype's own examples (identical)
  and looked up `modernPlayer` in the prototype (a toggle nothing read).
- Measured function lengths across the workspace for the step-3 list.

## What will survive

- Validated newtypes (`Id`, `Color`, `MediaSrc`, ...) mean a value in memory
  is well-formed. Most format rules sit with the type they constrain.
- Every bound lives in `limits.rs`, with a sentence on why.
- The append-only `MIGRATIONS` list with a comment per migration, plain
  SQL and TEXT columns, RFC 3339 timestamps, and full revision history.
  A stranger with `sqlite3` can read every course ever saved.
- The engine is deterministic with no I/O. Its module doc states the rules
  it defines (gating, cascades, scoring).
- Argon2 PHC strings record their own parameters, and only token hashes
  are stored.
- Comments are already sparse, factual and free of sprint numbers and
  names. I tried to keep that density.

## Findings, ranked by long-term risk

| # | Where | Risk | What will go wrong | Status |
|---|---|---|---|---|
| 1 | `crates/core/src/schema/course.rs:31`, `:441` | High | `schemaVersion` is written but never read, and a document without it decodes as the *current* version. The first incompatible change will have no upgrade path, and every stored revision (kept forever) must still decode. | Documented on the const and the field. Upgrade design written as decision 0001. **Recommended:** build the upgrade step before the first major bump. |
| 2 | `crates/player/src/engine.rs:148` `PlayerState` | High (not shipped yet) | Resume data an LMS keeps for years: `position`/`history` are flat indices, so a republished course with an inserted slide resumes learners on the wrong slide. `rng: u64` above 2^53 is corrupted by any JavaScript round trip. No version field. Unbounded size against SCORM 1.2's 4096-character `suspend_data`. | Documented on the type. **Recommended before the first SCORM/xAPI export:** store the current slide id (and history as ids), store `rng` as a string or `u32`, add `v`, and decide on a compact encoding. |
| 3 | `crates/core/src/schema/mod.rs` (whole format) | High | Nothing said that wire names, **serde default values** and casing are frozen, or that unknown fields are dropped (so an older build re-saving a newer document loses data). Casing is inconsistent by enum (kebab `quiz-pool`, camel `goToSlide`, lowercase, tag `type` vs `kind`), and time mixes ms and seconds. The next maintainer will "tidy" one of these. | **Fixed**: format-stability section in the schema module docs, plus decision 0001. |
| 4 | `crates/core/src/schema/blocks.rs:748` `BlockKind` | Medium | `rename_all` renames variants only. Each multi-word field relies on a hand-written `rename`; a forgotten one ships snake_case forever. `type_name()` hand-duplicates the serde tags. | **Fixed**: doc on the enum and a test (`wire_names_are_camel_case_and_match_type_name`) that fails on a missing rename, a snake_case key or a `type_name` mismatch (mutation-tested). |
| 5 | `crates/store/src/db.rs:164` | Medium | A database migrated by a newer build was silently used by an older one, which then reads and writes a schema it doesn't know. | **Fixed**: refused with `StoreError::Corrupt`, plus a test. Migration rules written above `MIGRATIONS`. |
| 6 | `crates/store/src/db.rs:23` (migration 1), `assets.rs` | Medium | `assets.kind` holds the file **extension**, not the asset type. The real record is the `metadata` JSON; the columns are copies. `course_slides.kind` is the slide `type` tag. | **Documented** (migration shipped, can't rename). `kind_name` pinned to the serde tag by a test. |
| 7 | `crates/core/src/access.rs:17`, `apps/server/src/auth.rs:191` | Medium | The server compares roles with `<`, relying on derived declaration order (smaller = more privileged). Reordering or inserting a variant silently changes who may grant what. The role strings are also stored in `memberships.role`. | **Fixed**: doc and a test pinning the order. |
| 8 | `crates/store/src/courses.rs:205` | Medium | `list_courses` sorts RFC 3339 *text*. It works only because every writer uses `to_rfc3339()` on UTC (`+00:00`). Mixing `Z` or local offsets breaks the order. | **Documented** in the module docs. Recommended: one `fn db_time(Timestamp) -> String` helper used by every writer. |
| 9 | `crates/core/src/schema/slides.rs:138`, `:564` | Medium | Stored fields nothing reads: all of `PlayerConfig` (including `modernPlayer`, a Storyline-style toggle the prototype never read either), and a results slide's `passingScore` (pass/fail uses `scoring.passingScore`). Three attempt limits exist (`scoring.maxAttempts`, question `maxAttempts`, results `maxRetries`). Authors and maintainers will edit the wrong one. | **Documented** on the types. Recommended: the studio should hide or label unread fields. |
| 10 | `crates/core/src/schema/course.rs:590`, the prototype importer | Medium | The import repair finds broken triggers by matching validator message text. Rewording a message silently disables it. (Step 1 noted this too.) | **Documented** at both ends. Recommended: an issue `code` field on `Issue`. |
| 11 | `ARCHITECTURE.md`, the prototype importer | Medium | The prototype was described as a sibling folder, and its schema exists only in that sibling repo. A future reader has neither. | **Fixed**: ARCHITECTURE says what the prototype was and that the fixtures (byte-identical copies of the prototype's examples) are the surviving record. The crate docs say the same. |
| 12 | `crates/core/src/schema/media.rs:17`, `blocks.rs:603` | Medium | The format names companies: `FontSource::Google` (Google Fonts), `VideoProvider::Youtube`/`Vimeo` (rendered via `youtube-nocookie.com` and `player.vimeo.com`). A course using them breaks when those services change, and it is never self-contained. | Recommended: exports should vendor Google fonts as files, and the studio should warn that provider video won't play offline or after the provider changes. |
| 13 | `crates/core/src/schema/blocks.rs:635`, `interactions.rs:457` | Low | `ButtonAction.target` / `HotspotAction.target` (a slide id as a plain string) and `QuizPass/QuizFail.questionId` are outside the integrity checks, so these references rot silently when slides are deleted. | ButtonAction documented. Recommended: check them in `check_integrity` (a validation tightening, so it needs the same care as step 1's #4). |
| 14 | `crates/core/src/schema/primitives.rs:82`, `blocks.rs:879`, `media.rs:44` | Low | `Background.image`, `Svg.src` and `FontEntry.url` are bare `String`s, despite ARCHITECTURE's "every URL slot is https or a relative path". | Recommended for the security step (changing the type is a validation tightening). |
| 15 | `crates/core/src/schema/blocks.rs:33` | Low | `ObjectState.overrides` is an untyped `BTreeMap<String, Value>`, a format with no schema, so its meaning is whatever the renderer does that year. | Recommended: type it (like `BlockOverride`) before any renderer reads it. Nothing reads it today. |
| 16 | `crates/core/src/schema/primitives.rs` `Position` | Low | Units were undocumented. Point lists (hotspot polygons, motion paths) have no renderer, so their frame of reference is still undecided. | **Documented** (stage px, top-left, group-relative), with the open question noted. |
| 17 | `crates/core/src/schema/course.rs:376` | Low | `createdAt`/`updatedAt` default to *now* at decode time, so decoding the same file twice gives different courses. | **Documented**. |
| 18 | `crates/core/src/schema/course.rs` `default_version` | Low | The author's course version and the schema version shared the literal `"1.0.0"` and a vague name. | **Fixed**: renamed to `default_course_version`, with a note distinguishing the two. |
| 19 | `crates/store/src/tenants.rs:62`, `users.rs:94` | Low | Unique violations are detected with `e.to_string().contains("UNIQUE")`, which depends on libSQL's message wording. | Recommended: check the error code, or pre-query as `create_course` does. |
| 20 | `crates/store/src/db.rs` | Low | Migration state lives in SQLite's `user_version`, and `foreign_keys`/WAL are set only for local files. On a hosted libSQL server, foreign keys may not be enforced. | Documented at the pragma. Recommended: verify against Turso before going hosted, or use a `schema_migrations` table. |
| 21 | `crates/player/Cargo.toml:15` | Low | The player's end-to-end test (`real_courses`) can only load courses through the prototype importer. Retiring the importer removes the player's best test. | Recommended: commit the imported SCORMCraft JSON as player fixtures. |
| 22 | `crates/player/src/engine.rs` `next_random` | Low | The draw algorithm is part of the reproducibility contract and was only named in a comment. | **Documented** (xorshift64*, changing it changes draws). |
| 23 | `crates/edit/src/ops.rs` | Low | The module claims ops "stay meaningful when sent", but they carry indexes that only hold against one revision, and nothing sends them yet. | **Documented**: not a wire contract yet. |
| 24 | `apps/studio/src/editor/inspector.rs` | Low | Clamps (`0..100` border, `1..1000` font size, ...) duplicate core's validation ranges by hand and will drift. Undo-coalescing keys are cryptic two-letter strings (`"bw"`, `"fs"`, `"rot"`). | Recommended: expose ranges from `scormcraft-core` and use field names as keys (step 3). |
| 25 | `README.md` | Low | The documented check commands (`cargo test --workspace`) weren't the ones actually used, and `SCORMCRAFT_STUDIO_DIR` was missing from the env table. | **Fixed**. |

## Format-stability notes

**Course JSON** (`scormcraft_core::schema`). This is the permanent format: every
revision in `course_revisions`, and soon every export. The rules are now in
the schema module docs and `docs/decisions/0001-course-format-stability.md`:

- Names, tags and **default values** are frozen.
- Unknown fields are dropped. That covers `Slide`, `Block` and `Question`,
  which are flattened, and most other structs. Thirteen small structs
  (style presets, per-breakpoint overrides, button and hotspot actions,
  fill-in-blank accepted answers, grid, scroll and guides config) use `deny_unknown_fields` and reject
  them instead.
- New enum values break older readers.
- Casing per enum:
  - `type` tags for slides, blocks, questions and freeform interactions
    are kebab-case.
  - `type` tags for trigger events, actions and completion rules are
    camelCase.
  - Fills, clips and background layers use a `kind` tag.
  - Font weights are the strings `"100"` to `"900"`.
  - Comparison operators are `"=="`, `"<="` and so on.
  - Link targets are `"_blank"` and `"_self"`.
- Time is in milliseconds, except a block's `startSec`/`durationSec`.

**SQL schema** (`crates/store/src/db.rs`). Migrations are append-only and
counted by `user_version`. A newer database is now refused. Courses are
plain JSON TEXT, so they can be read without SCORMCraft. The misleading column
names are documented above `MIGRATIONS`.

**Asset paths.** Courses store `media/<asset-id>.<ext>` verbatim, the
server serves it at `/api/tenants/{t}/media/{file}`, and exports will
bundle it there. The shape is permanent (noted in `assets.rs`).

**Resume state** (`PlayerState`). Not yet persisted, so still free to
change. Settle the four issues in finding #2 before it is. Once an LMS
holds it, changing it means supporting every old shape for the lifetime
of every enrolment.

**Edit ops** (`scormcraft_edit::Op`). Not a contract yet; see #23.

## Extra god-function and bad-code candidates for step 3

Beyond step 1's list (line counts measured):

1. `crates/core/src/schema/blocks.rs` `impl Validate for Block` (~83 lines),
   one arm per kind. Pairs naturally with splitting `BlockContent` per kind.
2. `crates/player/src/grade.rs` `grade_question` (~71 lines), one arm per
   question type.
3. `apps/studio/src/editor/toolbar.rs` `Toolbar` (~70 lines), with block
   defaults (sizes 400x80, 200x120, 180x48, image 400x300 capped at 800x600)
   inline in rsx. Name them as constants next to each other.
4. `apps/studio/src/auth.rs` `AuthPage` (~70 lines): sign-in and sign-up
   in one component.
5. `apps/studio/src/editor/inspector.rs` `BlockPanel` (~64 lines) and its
   local `num!` macro. The macro hides closure captures (`block`, `doc`,
   `done`); a small component would read more plainly.
6. `apps/studio/src/editor/inspector.rs` `patch` / `patch_slide` clone the
   **entire course** on every keystroke just to find one block. Borrow the
   peeked course instead.
7. `crates/store/src/tenants.rs` hosts `parse_id`/`parse_time`, which
   `courses.rs` and `users.rs` import from it. Move them to a `rows`/`codec`
   module so the timestamp format has one home (see #8).

## Changes made

All are documentation or tests except #5 (refuse a newer database) and #18
(rename of a private function). No wire format, HTTP shape or shipped
migration changed.

## Tests

Added 4 (102 to 106): `wire_names_are_camel_case_and_match_type_name`,
`roles_order_from_most_to_least_privileged`,
`reopening_migrates_once_and_a_newer_schema_is_refused`,
`kind_name_matches_the_serde_tag`. Native tests and clippy
(`-D warnings`) pass, and the wasm build of studio and player-web succeeds.
