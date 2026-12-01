# SCORMCraft Architecture

SCORMCraft is the production successor to Lectern, a TypeScript proof of
concept kept outside this repository (it sat next to it, at `../Lectern`).
SCORMCraft is written entirely in Rust, UI included. Lectern is
**reference material, not a spec**: we keep what it proved, such as the course
model, the player semantics, and the SCORM/xAPI output, and drop what it got
wrong.

## Principles

1. **Data-driven.** The server owns course data. There is no `localStorage`,
   IndexedDB or sql.js blob acting as the source of truth. Clients
   are views over the API.
2. **The schema is the product.** Block types, triggers, themes and templates are
   described as data in `scormcraft-core`. The editor and player are generic
   interpreters of that data, not hand-wired per feature.
3. **One domain model, many surfaces.** The same `scormcraft-core` types compile
   into the server, the WASM player, the studio UI and the CLI.
4. **Storage behind a trait.** `scormcraft-store` defines repository traits. The
   backend is libSQL: a local SQLite file today, and a hosted libSQL server
   such as Turso later by changing only the connection URL. Media bytes sit
   behind `BlobStore`, which writes to the local filesystem for now and can
   move to S3 or R2 later. Tests use `:memory:` databases.

## Layout

```
apps/
  server/   axum HTTP API: auth, tenants, courses, assets, publish jobs
  studio/   Dioxus authoring UI: web (WASM) + desktop from one codebase
  player-web/ the browser player
  cli/      validate / import / publish from the command line
crates/
  core/            domain model: course, scenes, slides, blocks, triggers,
                   validation and bounds (successor to Lectern packages/core)
  api/             request/response types shared by server and clients
  store/           repository traits, libSQL backend, blob storage
  auth/            sessions, roles, tenant permissions
  player/          course runtime state machine; compiles to WASM for LMS use
  render/          CSS, HTML sanitising, animation, Dioxus slide components
  player-ui/       learner-facing player UI, shared by player-web and studio
  edit/            edits as invertible ops, undo/redo history
  scorm/  xapi/    LMS packaging + statement generation
  export/          publish pipeline (SCORM, xAPI, HTML, PDF)
  pptx/  docx/     document importers
  story/           Storyline `.story` importer (scenes, slides, text, audio,
                   captions, timeline, states, layers, triggers, quizzes)
  i18n/            localisation
  templates/  theme-packs/   data-defined templates and themes
  lectern-import/  converts Lectern `.lectern` / course JSON into SCORMCraft
```

## Lectern → SCORMCraft mapping

| Lectern | SCORMCraft |
|---|---|
| `packages/core` (Zod) | `crates/core` (serde + validation) |
| `apps/web` (React, sql.js + IndexedDB) | `apps/studio` (Dioxus) + `apps/server` |
| `apps/desktop` (Tauri) | `apps/studio` desktop target |
| `packages/player` | `crates/player` (WASM) |
| `packages/scorm`, `xapi`, `export`, `pptx`, `docx` | same-named crates |
| `packages/auth` (scaffold) | `crates/auth` + server |
| `tools/cli`, `tools/migrate` | `apps/cli`, `crates/lectern-import` |

## Phases

Status as of October 2026.

1. **Foundation** (done): the domain model in `core`, storage in `store`,
   auth, the server serving course create/read/update/delete, and Lectern
   import. All four Lectern example courses import cleanly.
2. **Runtime** (done): the player plays a course in the browser via WASM.
   The engine lives in `crates/player`, rendering in `crates/render`, and the
   app in `apps/player-web`.
3. **Studio** (first version done): Dioxus editor over the API. Done:
   outline, canvas (select, move, resize, nudge, copy/paste), inspector for
   common blocks, slides, questions and course settings, undo/redo,
   autosave with conflict detection, assets, and preview. Still to do:
   triggers, timeline, layers, rich-text editing, and every question type.
4. **Import**: Storyline `.story` and PowerPoint `.pptx` straight into
   SCORMCraft. Moved ahead of publishing because customers' existing content
   lives in those formats. Lectern import stays as is.
5. **Publish**: SCORM 1.2/2004, xAPI and HTML export.
6. **Polish**: DOCX import, white-label, review workflow, collaboration.

## Domain model decisions

These are deliberate breaks from Lectern's schema (`crates/core`):

- **Validated types.** Ids, colours, locales, asset paths and media URLs are
  newtypes checked at deserialize, so a `Color` in memory is always safe
  to put in CSS. Ranges, sizes and cross-field rules are checked by
  `Validate`, which reports every issue with a JSON-pointer path.
- **Ids are unique course-wide**, across scenes, slides, layers, blocks,
  variables, pools, questions and components. Any entity is addressable by id alone,
  which is what the API's edit operations rely on.
- **Integrity is part of validation.** Triggers, timelines, freeform
  interactions, quiz pools, masters, components and branching paths must
  point at things that exist.
- **Tenancy and the asset library are not in the course document.** They
  are server records. Courses refer to media by path or https URL, and
  export bundles the files.
- **Nested blocks are typed.** Groups, containers, scroll panels and
  template slots hold real `Block`s, not `any`, with depth bounded by
  `MAX_GROUP_DEPTH`.
- **Per-type defaults live on the type.** For example, shapes and buttons
  default their fill through `BlockKind::default_fill`, not a duplicated
  `fill` field.
- **Tighter strings.** Per-block text uses the 5k per-block cap. Gradients
  in question chrome are typed `Fill`s rather than raw CSS strings. Every
  URL slot is https or a relative path.
- **Legacy shapes are not accepted by core.** `lectern-import` converts
  them before parsing: bare-string `altText`, bare-string fill-in-blank
  answers, the `assets` map, and broken ids. Lectern's Storyline converter
  wrote `"utf-8"` as every slide id in its `examples/*Jedi*.json` (copied
  into `crates/lectern-import/tests/fixtures`), so these files need their
  ids re-minted.

## Long-lived formats

The course JSON is stored one document per saved revision (the newest 100
saves of a course, one a day for 90 days, and any named or reviewed one are
kept; older ones are pruned, and both numbers are settings), and will ship
inside exported packages. Its rules (names and defaults frozen,
casing per enum, units, `schemaVersion`) are in the `scormcraft_core::schema`
module docs and [decision 0001](docs/decisions/0001-course-format-stability.md).
The SQL schema changes only by appending to `MIGRATIONS` in
`crates/store/src/db.rs`. The player's resume state (`PlayerState`) is not
persisted yet; settle its open questions, listed on the type, before the
first SCORM or xAPI export ships.
