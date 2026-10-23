# Podium Architecture

Podium is the production successor to Lectern (the proof of concept at
`../Lectern`). It is written entirely in Rust, UI included. Lectern is
**reference material, not a spec**: we keep what it proved, such as the course
model, the player semantics, and the SCORM/xAPI output, and drop what it got
wrong.

## Principles

1. **Data-driven.** The server owns course data. There is no `localStorage`,
   IndexedDB or sql.js blob acting as the source of truth. Clients
   are views over the API.
2. **The schema is the product.** Block types, triggers, themes and templates are
   described as data in `podium-core`. The editor and player are generic
   interpreters of that data, not hand-wired per feature.
3. **One domain model, many surfaces.** The same `podium-core` types compile
   into the server, the WASM player, the studio UI and the CLI.
4. **Storage behind a trait.** `podium-store` defines repository traits. The
   first backend is Postgres for documents/metadata plus an S3-compatible
   object store for media. Tests use an in-memory backend.

## Layout

```
apps/
  server/   axum HTTP API: auth, tenants, courses, assets, publish jobs
  studio/   Dioxus authoring UI: web (WASM) + desktop from one codebase
  cli/      validate / import / publish from the command line
crates/
  core/            domain model: course, scenes, slides, blocks, triggers,
                   validation and bounds (successor to Lectern packages/core)
  api/             request/response types shared by server and clients
  store/           repository traits + Postgres/S3 + in-memory backends
  auth/            sessions, roles, tenant permissions
  player/          course runtime state machine; compiles to WASM for LMS use
  scorm/  xapi/    LMS packaging + statement generation
  export/          publish pipeline (SCORM, xAPI, HTML, PDF)
  pptx/  docx/     document importers
  i18n/            localisation
  templates/  theme-packs/   data-defined templates and themes
  lectern-import/  converts Lectern `.lectern` / course JSON into Podium
```

## Lectern → Podium mapping

| Lectern | Podium |
|---|---|
| `packages/core` (Zod) | `crates/core` (serde + validation) |
| `apps/web` (React, sql.js + IndexedDB) | `apps/studio` (Dioxus) + `apps/server` |
| `apps/desktop` (Tauri) | `apps/studio` desktop target |
| `packages/player` | `crates/player` (WASM) |
| `packages/scorm`, `xapi`, `export`, `pptx`, `docx` | same-named crates |
| `packages/auth` (scaffold) | `crates/auth` + server |
| `tools/cli`, `tools/migrate` | `apps/cli`, `crates/lectern-import` |

## Phases

1. **Foundation**: the domain model in `core`, `store` traits, and the server
   serving course CRUD. Lectern example courses import cleanly.
2. **Runtime**: the player plays a course in the browser via WASM.
3. **Studio**: Dioxus editor over the API (canvas, blocks, timeline, triggers).
4. **Publish**: SCORM 1.2/2004, xAPI, HTML, PDF export jobs.
5. **Import and polish**: PPTX/DOCX import, multi-tenancy, white-label, review.
