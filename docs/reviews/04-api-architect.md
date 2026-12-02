# Review 04: API design

Step 4 of the quality pipeline. Scope: the shape of the HTTP API (`apps/server`,
`crates/api`, the studio's client), not its security. There are no external
consumers, so breaking changes were made now and recorded below; the studio
client, tests and README moved with them.

## What the API looked like

Routes under `/api`, JSON bodies, one `ErrorBody` for errors the handlers
built, cookie or bearer auth with a CSRF header. Mostly clean; the problems
were at the edges and in the things that are expensive to change later:

| # | Finding | Severity |
|---|---|---|
| 1 | No version in the path. Every future breaking change would be a flag day for clients that already exist by then. | High (cheapest to fix now) |
| 2 | Axum's own rejections (bad `Path<Id>`, bad revision, missing `?name=`, wrong content type, 405, 413, a rejected `Bytes` body) answered plain text or an empty body. Clients needed two error parsers. | High |
| 3 | A failed prototype import returned `400 malformed` with only the final error and dropped the importer's notes, which explain the failure. A conversion that produced an invalid course is a validation failure, not a syntax error. | Medium |
| 4 | Lists (courses, assets, revisions) returned bare arrays with no way to page. Adding paging later to a bare array is a breaking change; adding it to an envelope is not. | High |
| 5 | Error codes were free strings with the status doing double duty: login failure and an expired session were both `unauthorized` ("sign in required" for a wrong password); a missing CSRF header was a generic `forbidden`; oversized and wrong-content-type bodies were `malformed`. | Medium |
| 6 | Body-shape errors (valid JSON, wrong shape) were `400 malformed`, but `/validate` and every other "the content is wrong" case use `422` with issues. | Medium |
| 7 | `Authed` ran after `Path`/`Query`/body extractors, so an unauthenticated caller got parameter errors before `401`. | Low |
| 8 | Creates returned `201` with no `Location`; signup returned `200` though it creates a user. A 401 had no `WWW-Authenticate`. | Low |
| 9 | No machine-readable description, so docs and the router could drift unnoticed. | Medium |
| 10 | No request id, so a client report could not be matched to a log line. | Low |

## What changed

All of it is covered by tests in `apps/server/tests/api.rs`, `tests/openapi.rs`
and `src/page.rs`.

- **`/api/v1`** (`crates/api::API_PREFIX`). Everything but `/healthz` moved
  under it. `/api/anything-else`, including the old unversioned paths, is a
  JSON `404 not_found`.
- **One error shape, produced everywhere.** `ApiPath`, `ApiQuery` and
  `JsonBody` extractors replace axum's, and a `json_errors` layer rewrites any
  other non-JSON error under `/api` (405 keeps `Allow`; 413, 415 and rejected
  `Bytes` bodies get their codes). The layer is a safety net; handlers and
  extractors still build the right error themselves.
- **Error codes are a closed, documented set** (`crates/api::error_code`),
  listed in the README and the OpenAPI document and kept equal to the server's
  set by a test. New codes: `invalid_credentials`, `csrf_required`,
  `method_not_allowed`, `payload_too_large`, `unsupported_media_type`.
- **Status rule, stated once:** `400 malformed` = could not be parsed;
  `422 invalid` = parsed, breaks a rule, with `issues[].path` (JSON pointer,
  `""` for the whole body). Wrong-shape JSON is now `422` (was `400`).
- **Prototype import** errors carry `notes` (new optional `ErrorBody.notes`).
  Conversion that yields an invalid course is `422 invalid` with issues and
  notes; non-JSON is `400`; JSON that is not a prototype course is `422`; too
  large is `413`. The studio shows the notes under the issues.
- **Pagination.** `GET` on courses, assets and revisions returns
  `Page<T> = { items, nextCursor }`, newest first, `?limit=` 1 to 200
  (default 50), opaque `?cursor=`. The cursor is a keyset (fixed-width time
  plus id, or zero-padded revision), not an offset, so rows added or deleted
  between requests never repeat or skip an item (tested). Slides use the same
  envelope without paging. The stores still return a tenant's full list; the
  key becomes a `WHERE key < ?` when that matters, with no client-visible
  change. The studio follows cursors to the end.
- **Auth semantics.** `401` carries `WWW-Authenticate: Bearer`; wrong
  credentials are `401 invalid_credentials`; extractors now run `Authed`
  first, so unauthenticated callers learn nothing from parameter errors.
- **`Location`** on every `201` (course create, import, asset upload);
  signup is `201`.
- **`x-request-id`** on every response (a safe caller-supplied value is kept,
  else generated); it is in the trace span of the request's log lines.
- **OpenAPI 3.1** at `apps/server/openapi.json`, served at
  `/api/v1/openapi.json`. `tests/openapi.rs` fails when: a documented path or
  method does not exist in the router, a router path is undocumented, a
  documented method is missing (every undocumented method must answer 405),
  a `$ref` dangles, the error-code enum differs from the server's, or the
  served document differs from the file. Not checked: request and response
  schemas against real payloads (see below).

## Breaking changes (old -> new)

| # | Old | New |
|---|---|---|
| 1 | `/api/...` | `/api/v1/...` (all routes except `/healthz`) |
| 2 | List responses were bare arrays: courses, assets, revisions, slides | `{ "items": [...], "nextCursor": null \| "..." }`; courses/assets/revisions are paged (50 default) |
| 3 | `POST /auth/signup` -> `200` | `201` |
| 4 | Wrong password -> `401 unauthorized` | `401 invalid_credentials` (`unauthorized` now means no or expired session) |
| 5 | Cookie write without CSRF header -> `403 forbidden` | `403 csrf_required` |
| 6 | Valid JSON of the wrong shape -> `400 malformed` | `422 invalid`, one issue at path `""` |
| 7 | Oversized body -> `400 malformed` or plain text | `413 payload_too_large` |
| 8 | Missing/wrong `Content-Type` on a JSON route -> `400 malformed` | `415 unsupported_media_type` |
| 9 | Bad id or number in path/query, wrong method, unknown route sometimes -> plain text/empty body | `400 malformed` / `405 method_not_allowed` / `404 not_found`, all as `ErrorBody` |
| 10 | Upload without `?name=` -> plain-text `400` | `422 invalid`, issue path `/name` |
| 11 | Prototype import failure -> `400 malformed`, no notes | `422 invalid` with `issues` and `notes` (`400` only for non-JSON, `413` if too large) |
| 12 | `ErrorBody` had no `notes` | optional `notes` array (additive for readers) |
| 13 | Unauthenticated request with a bad parameter -> parameter error | `401` first |

Library-level: `ErrorBody` gained a field (struct literals need `notes`),
`scormcraft_api::Page`, `API_PREFIX`, `REQUEST_ID_HEADER`, `error_code` are new.

## Decisions and the things deliberately left alone

- **Course saves stay a full-document `PUT {revision, course}`.** It is the
  simplest correct thing, atomic, and gives a full revision per save. The
  studio's invertible ops (`crates/edit`) make a patch possible later, and the
  design leaves room: `PATCH /tenants/{t}/courses/{c}` with
  `{ revision, ops: [...] }`, the same `revision` field and the same
  `409 conflict` + `currentRevision` for concurrency (one mechanism, not
  `If-Match` as well), the server applying ops then running the same
  validation and revision write as `PUT`, and `200 CourseResponse`. Because it
  is a new method on an existing path it is additive within `/api/v1` and the
  OpenAPI test already treats an undocumented method as an error until it is
  written down. Not built: it needs an op wire format, which is a long-lived
  format and deserves its own decision record.
- **No `ETag`/`If-Match`, no `Idempotency-Key`.** Creates are idempotent by
  design (client-chosen ids: a replay is `409 already_exists`; the prototype
  import takes its id from the file). A `PUT` replay after a lost response is
  a `409` with `currentRevision`; the client can `GET` and see its own save.
  The one non-idempotent write is asset upload (a retry stores a duplicate).
  Add `Idempotency-Key` for that when uploads get retried automatically.
- **`/media/{file}` stays beside `/assets/{id}/content`.** They are not
  duplicates: `media/{file}` exists so course-relative paths (`media/x.png`)
  resolve against `/api/v1/tenants/{t}/` in the studio exactly as in an exported
  bundle. It is documented as that. Removing it would force the studio to
  rewrite every media URL.
- **`POST /members` adds or changes a role** (`204`). A `PUT /members/{user}`
  would be more REST-pure but members are addressed by email and the user id
  is not known to the caller; left as is.
- **Single resources are not wrapped** (`CourseResponse` is the resource plus
  revision metadata); only collections have an envelope, because only they
  need room to grow (paging).
- **Error body stays flat** (`{error, message, issues}`), not nested under
  `error` or RFC 9457 Problem Details. It works, the studio and tests use it,
  and changing it buys nothing now.
- **No sort/filter/field-selection parameters.** Lists have one fixed order
  (newest first). Adding `?q=`/`?sort=` later is additive; no consumer needs
  them yet.
- **No CORS, no HATEOAS links, no `HEAD`.** The API is same-origin with the
  studio; there is nothing to configure or link to yet.
- **Page keys for courses use `updatedAt`.** A course saved while a client is
  paging moves to the front and is not repeated; a client that needs a
  consistent snapshot should page quickly. Same for assets (`createdAt`, which
  never changes).
- **OpenAPI is hand-written JSON, not generated.** A generator (utoipa,
  aide) would be a new dependency and macro annotations on every handler;
  the route/method/ref/code test gives the drift protection that matters. The
  course document is described as a free-form object that points at the
  format decision record, since its schema is the long-lived format and not
  part of the transport. A natural next step is validating response bodies in
  the tests against the schemas (needs a JSON Schema crate as a dev
  dependency).
- **No new dependencies.**

## For the security steps (5 and 6)

Noted, not changed:

1. **Rate limiting** is not implemented. `login` and `signup` (Argon2 work per
   request) are the obvious targets. The error shape is ready: add
   `rate_limited` to `error_code` and the OpenAPI enum, `429` with
   `Retry-After`; the error-code test will insist both change together.
2. **Email enumeration:** `signup` answers `409 already_exists` for a taken
   email, and `POST /members` answers `422` "no user with that email" to any
   admin. Both are oracles. Login is constant-time-ish (dummy hash) and
   returns one code for both failures.
3. **Tenant existence:** non-members get `404`, but a malformed tenant id is
   `400`; that leaks only the id's shape, not existence, which seems fine.
4. **`Cache-Control: private, max-age=31536000, immutable`** on asset
   content. `/assets/{id}/content` is immutable by id; `/media/{file}` is by
   path, and a deleted-then-reuploaded name could serve a stale file from a
   browser cache for a year. Review whether `immutable` belongs on the
   path-addressed route.
5. **`x-request-id`** accepts a caller value (1 to 64 chars of `[A-Za-z0-9_-]`)
   into logs; the charset prevents injection, but a caller can pick the id.
6. **CSRF header** is checked for presence only (`SameSite=Lax` plus the fact
   that a custom header forces a CORS preflight is the defence). There is no
   CORS layer; keep it that way or revisit.
7. **`/validate`** accepts any authenticated user's body up to the JSON limit
   (16 MiB) and runs full validation: a CPU lever. It does not need a tenant.
8. **Upload content types** are trusted from the `Content-Type` header (the
   file is served back with that type, `nosniff` and a sandbox CSP).
   Content sniffing/validation of the bytes is a step-5 question.
9. **Course JSON slots** `Background.image`, `Svg.src`, `FontEntry.url` are
   still bare strings (review 02, item 14).
10. **Orphan user on signup** if tenant creation fails after the user is
    created (review 01); API-visible as a user who cannot sign up again.

## Verification

- `cargo test --workspace --exclude scormcraft-studio --exclude scormcraft-player-web`:
  135 tests pass (was 122): 5 more end-to-end API tests, 5 OpenAPI contract
  tests, 3 pagination unit tests.
- `cargo clippy --workspace --all-targets ... -- -D warnings`: clean.
- `cargo build` and `cargo clippy` of `scormcraft-studio` and `scormcraft-player-web`
  for `wasm32-unknown-unknown`: clean.
