# Review 03: refactor pass

Scope: the god-function and bad-code lists at the end of reviews 01 and 02,
restructured without changing behaviour. No course JSON, HTTP shape or
migration changed. API design, security and browser tests are steps 4 to 7;
what this pass noticed for them is listed at the end.

## Method

For each target: read it and its callers, then check how well tests pin it.
Where coverage was thin, characterisation tests went in first, in their own
commits, recording what the code does today (including known gaps) so that
the refactor commit after them had to keep it. The refactor then split the
function along the lines its own comments and match arms already drew.
Every commit ran `cargo test` (exit code checked) and clippy with
`-D warnings`. Studio and player-ui commits also ran the wasm build and wasm
clippy.

Two kinds of pinning were used where unit tests would be too thin:

- **Rendered markup.** `crates/render/tests/ssr.rs` renders one block of
  every kind (plus provider video and grid/stacked containers) and compares
  the HTML with `tests/fixtures/every_block_kind.html`.
- **Import output.** The prototype importer's fixture test imports all
  four prototype fixtures and compares course, assets and notes with
  `tests/fixtures/imported/*.json`. Ids the importer mints are numbered by
  first appearance, so the files are stable. The `course` member of each
  file is a valid SCORMCraft course, which covers review 02's #21 (player
  fixtures that don't need the importer).

Both regenerate with `SCORMCRAFT_BLESS=1`, which should be used only for an
intended change, with the diff reviewed.

## Targets

Lengths are lines, measured before (`647fd25`) and after.

| Target | Before | After |
|---|---|---|
| `core` `check_integrity` | 176-line fn, a `missing` closure, seven lookup sets as locals | 10-line driver; `CourseIds` and `SlideIds` hold the lookup sets; `check_unique_ids`, `all_ids`, `check_slide_refs`, `check_block_refs`, `check_trigger_refs`, `check_event_refs`, `check_action_refs`, `check_branching_paths`; longest 34 |
| `core` `impl Validate for Block` | 83 | 63, still one arm per kind; the two multi-line arms are `validate_range_control` and `validate_template_instance` |
| `core` `impl Validate for Question` | 45, drag-drop rules nested inline | 22; `validate_drag_drop` (20), and `DropZone` validates itself |
| `render` `BlockContent` | 182-line match with inline rsx | moved to `components/content.rs`: a 48-line dispatcher over one plain function per kind (`text`, `image`, `video`, `audio`, `button`, `grid`, ...); longest 34 (`video`) |
| `render` `css::block_box` | 69 | 30, as a list of parts; `box_geometry`, `box_paint`, `border_css`, `transition` |
| `edit` `apply` | 124, one arm per op | 28-line table; `insert_scene`, `remove_scene`, `rename_scene`, `insert_slide`, `remove_slide`, `move_slide`, `replace_slide`, `insert_block`, `remove_block`, `move_block`, `replace_block`, `apply_batch`; longest 17 |
| `player` `Player::act` | 100, with a `nav` closure | `act` (33) for the four navigating actions, `go_or_refuse`, and `act_in_place` (53, one short arm per action); `set_paused`, `restart_timeline` |
| `player` `Player::tick` | 61 | 16; `advance_timeline`, `cross_cue_points`, `auto_advance` |
| `player` `grade_question` | 71, two closures shared by five arms | 15; `Marks` (`overall`, `all_or_nothing`, `proportional`) and one function per question type |
| Prototype importer `remint_ids` | 93: a nested `walk` threading five parameters and a nested `fix_refs` holding a closure | 18-line driver over `Reminter` (pass 1) and `RefRewrite` (pass 2), each with `walk` |
| Prototype importer `walk_reshape` | 73 | 20; `reshape_trigger_action`, `replace_empty_media`, `wrap_bare_event` |
| `store` `create_asset` | 61 | 15; `unsupported_type`, `new_record`, `insert_row` |
| `store` `parse_id`/`parse_time` | in `tenants.rs`, imported by `courses.rs` and `users.rs` | `rows.rs`, with `db_time()`, which every timestamp writer now uses (review 02's #8). The ordering rule is documented there |
| studio `inspector.rs` | 640 lines: `KindPanel` 155, `QuestionPanel` 79, `BlockPanel` 64 with a `num!` macro, `AssetPicker` 58 | `inspector.rs` 40 lines plus `inspector/{fields,asset_picker,block,slide}.rs`. Longest: `text_section` 53, `button_section` 50, `CoursePanel` 50, `ChoicesEditor` 46 |
| studio `num!` macro | hid its captures of `block`, `doc`, `done` | `setter(doc, &block, field, \|x, v\| ...)` builds `on_change` with explicit captures; `question_setter` does the same for questions |
| studio undo keys | `"bw"`, `"fs"`, `"rot"`, `"ta"`, `"choice{i}"`, ... | the field's course-JSON name: `position.x`, `border.width`, `style.fontSize`, `question.choices.{i}.text`. Same grouping as before (see below) |
| studio `patch` | held the course `Arc` across `doc.edit`, so `Arc::make_mut` copied the whole course on every keystroke | copies the block out and drops the borrow first. The canvas drag (every pointer move) and arrow-key nudge had the same problem and are fixed the same way. `CoursePanel` cloned the whole course on every render and now clones the three settings it shows |
| studio selects | a `match` from strings plus `format!("{:?}").to_lowercase()` to mark the selected option | one `(value, option, label)` table per select (`TEXT_ALIGNS`, `SHAPES`, `BUTTON_ACTIONS`, `NAVIGATION_MODES`) and `chosen()` |
| studio `Outline` / `SlideRow` | 61 / 78, inline closures for every edit | `Outline` 19, `SceneSection` 32, `SlideRow` 34, `SlideTools` 28; edits are `add_scene`, `open_slide`, `duplicate_slide`, `delete_slide`, `rename_slide`; `kind_badge` |
| studio `Canvas` | 112 | 83 (mostly rsx); `drag_to`, `fit_scale`, `ResizeHandles`, `select_on_press`, `selection_key`, `current_blocks`; zoom limits, fit margin and nudge steps are constants |
| studio `Toolbar` | 70, block defaults inline in rsx | 35; `TEXT_SIZE`, `SHAPE_SIZE`, `BUTTON_SIZE`, `IMAGE_SIZE`, `IMAGE_MAX`, `TEXT_FONT_SIZE` side by side; `new_text`/`new_shape`/`new_button`, `upload_and_insert_image`, `SaveStatus` |
| studio `AuthPage` | 70, five `if signing_up() {..} else {..}` in rsx | 68; the wording and password rules are two `Mode` constants, `SIGN_IN` and `SIGN_UP`; `auth_error` |
| studio `LibraryPage` | 116 | 82; `CourseRow` (44), `create_blank`, `import_file` |
| player-ui `QuestionView` | 155, state for every question type in one component | 57; `ChoiceInputs`, `TrueFalseInputs`, `TextInput`, `MatchingInputs`, `PlacementInputs` own their state and report the answer so far; `unanswered()` is what Submit sends before any input |
| player-ui `Player` / `Ctl::apply` | 88 / 45 | 46 / 27; `use_engine_clock`, `block_input`, `key_input`, `Viewport` (owns the scale); `refusal_text`, `rejected_text`, `play_audio`, `open_url`; `MAX_TICK_MS` |

## Left as is, and why

- **`reshape_question_chrome`** (prototype importer, 50 lines). It is a
  field-by-field mapping from the prototype's chrome to SCORMCraft's, and it reads top
  to bottom like the mapping table it is. Splitting it would scatter that
  table.
- **The remaining one-arm-per-kind matches**: `Block::validate`,
  `act_in_place`, `apply`'s setting arms, `BlockContent`'s dispatch,
  `KindPanel`. Each arm is now a line or two, so the match is a lookup
  table.
- **`grade_freeform`** (44). It has five short arms and no shared state.
- **`AuthPage` (68) and `Canvas` (83)** are still long, but nearly all of
  it is markup. The logic left inline in each is a line or two.
- **`Background`** (render, 43), `css::text` (43), `Player::enter` (38),
  `handle` (49). They weren't on either list and each does one thing.
- **Clamps in the studio** duplicate core's validation ranges (review 02's
  #24). They are now named constants next to their use, with the core rule
  they mirror in the comment (`MAX_BORDER_WIDTH`, `MAX_FONT_SIZE`,
  `MAX_POINTS`, `MAX_PASSING_SCORE`). Exporting the bounds from
  `scormcraft_core::limits` would remove the copy, but it means touching the
  validators in four schema files. It is better done together with the
  issue-code work (review 02's #10).

## Behaviour notes

Nothing a learner or a stored document can observe changed. Changes that
can be observed:

- **Undo keys** were renamed, not regrouped. Two existing groupings are
  probably unintended, and were kept and documented on `ChoicesEditor`.
  Toggling "correct" on different choices merges into one undo step, and so
  do consecutive adds or removes. Review 01's #10 fixed the same kind of
  issue for the canvas nudge.
- **Performance**: field edits, drags and nudges no longer copy the whole
  course, and the toolbar no longer re-renders on every save-state change
  (`SaveStatus` reads it instead).
- **Outline rename state** is held per scene instead of one shared
  `Option<Id>`. Only one field can have focus, so what the user sees is the
  same.
- **`grade_matching`** now shares drag-drop's zero-parts guard, so it gives
  0 points instead of NaN. This is unreachable for a validated course,
  which needs at least two pairs.
- **Commit `fa41ec9`** (`store: declare the rows module`) passes the tests
  but has a dead-code warning under clippy, because the new module isn't
  used until the next commit. The one-file-per-commit rule made that
  unavoidable. Every other commit is clippy-clean.

## Tests

106 to 122 (16 added). Every one was committed before the refactor it
guards:

- core: `every_dangling_reference_kind_is_reported_with_its_path` (exact
  path and message of every integrity error, which the prototype importer relied
  on), `per_kind_validation_issues` (blocks), `per_kind_question_issues`
- render: `every_block_kind_renders_as_pinned` (SSR fixture),
  `block_box_with_every_property`
- edit: `insert_replace_and_setting_ops_invert_exactly`,
  `every_op_rejects_bad_targets_and_indexes`
- player: `each_in_place_action_emits_exactly_its_effects`,
  `each_navigating_action_lands_or_is_refused`,
  `ticks_fire_cues_timed_triggers_loops_and_auto_advance`,
  `true_false_and_overall_feedback`,
  `fill_in_blank_case_and_answer_feedback`,
  `drag_drop_gives_partial_credit_and_zone_feedback`
- prototype importer: `every_fixture_imports_to_the_pinned_output`,
  `references_to_an_invalid_id_shared_by_several_entities_are_reported`
- store: `created_asset_record_and_cleanup_on_a_failed_insert`

The studio still has no unit tests. Its refactors were checked by the wasm
build and wasm clippy only. Step 7's Playwright tests should cover the
inspector (field edits and undo grouping), outline, canvas drag, nudge and
paste, and the library.

## Noticed for steps 4 to 6

| Step | Where | Note |
|---|---|---|
| 4 | The prototype importer's `RefRewrite` | A reference to an invalid id that several entities shared can't be rewritten, so it keeps the invalid id. The course then fails to decode (`Invalid { Json at scenes[0].slides[0] }`), and `drop_broken_triggers` never gets to drop the trigger. The prototype import route answers 400 `malformed` (only `CourseError::Invalid` becomes 422), drops the notes that explain why, and turns away a file that could be repaired. Pinned as is by `references_to_an_invalid_id_shared_by_several_entities_are_reported`. |
| 4 | `crates/player` `tick` | Confirmed by the new tick test: wrapping a looping timeline fires neither `timelineEnd` nor the cues crossed in the wrap tick (review 01's deferred item). The test pins today's behaviour, so a fix must update it. |
| 4 | `crates/core` `NavDirection` | `lockNavigation`/`unlockNavigation` without a `direction` mean `next` only. An author who writes `unlockNavigation` after `lockNavigation { direction: "prev" }` unlocks nothing. This is documented by the action test, but the studio should state the default when it exposes these actions. |
| 5-6 | `crates/player-ui` `media`, `play_audio` | Both build JavaScript strings for `document::eval`. `media` interpolates block ids into a selector and relies on `Id` validation. `play_audio` JSON-quotes the URL. Both are worth a look in the security pass. |
| 5-6 | `crates/render` `content::video` | The provider iframe has `allow-scripts allow-same-origin` (needed by YouTube and Vimeo). Embeds and SVG markup are isolated (no same-origin, data-URL `<img>`). |
| 5-6 | `crates/store` `create_asset` | The blob is written before the row. If the insert fails, the cleanup is best effort (`let _ =`), so a failed delete leaves an orphan blob. The cleanup test depends on SQLite enforcing foreign keys, which is only switched on for local files (review 02's #20). |
| 5-6 | `apps/studio` inspector | Studio clamps are only UX. The server's validation is the real bound, so nothing here is a security boundary. |

## Commits

`a344312` to the commit adding this report, on `quality-pass`: 45 refactor
and test commits, one file each, then this document.
