# Red Team Remediation Report
**Lead:** Crimson
**Date:** 2026-10-23
**Black Team Report:** `BLACK-TEAM-PENTEST.md` (Mr BlackKeys, 3 Medium, 7 Low, MBK-001 to MBK-010)
**Branch:** `quality-pass`

## Summary
| Severity | Found | Fixed | Remaining |
|----------|------:|------:|----------:|
| CRITICAL | 0 | 0 | 0 |
| HIGH | 0 | 0 | 0 |
| MEDIUM | 3 | 3 | 0 |
| LOW | 7 | 7 | 0 |

MBK-004 is fixed for member-add. Its sign-up half is accepted residual risk,
as the owner decided (see the finding).

## Dispatch Log
| Finding | Specialist(s) | Status |
|---------|---------------|--------|
| MBK-001 Rate limiting / Argon2 amplification | AuthFixer, Hardener | Fixed, verified live |
| MBK-002 Security headers / CSP | ConfigFixer, Refactor (eval removal) | Fixed, verified live in headless Chrome |
| MBK-003 Uploads buffered in memory | Refactor, Hardener | Fixed, verified live (RSS measured) |
| MBK-004 Account enumeration | AuthFixer, Blueprint (invitations) | Fixed (member-add); sign-up accepted residual |
| MBK-005 Embed runs unsanitised HTML/JS | InjectFixer, ConfigFixer | Fixed, verified in headless Chrome |
| MBK-006 Cookie not `Secure` by default | AuthFixer, Hotfix | Fixed, verified live |
| MBK-007 `immutable` on path-addressed media | ConfigFixer, Hotfix | Fixed, verified live |
| MBK-008 Last owner / orphan user | Blueprint, Refactor | Fixed, verified live and by test |
| MBK-009 Cross-tenant course-id oracle | Blueprint (schema) | Fixed, verified live |
| MBK-010 `/validate` CPU lever | Hardener | Fixed, verified live |

## Findings

### MBK-001 (Medium): No rate limiting on `auth/*`
- **Approach:** AuthFixer (throttle per account and per source) and Hardener
  (bound the expensive work itself).
- **Fix:** `apps/server/src/limit.rs` adds in-memory token buckets
  (`Limiter`), one set per server process, and a semaphore that caps
  concurrent Argon2 work.
  - Login is limited per client address on every attempt (default 20 per
    minute) and per email on failures (10 per 15 min, one back every 90 s).
    A successful login gives its token back. Unknown emails are throttled the
    same way, so the limit doesn't reveal whether an account exists.
  - Sign-up is limited per address (10 per hour) and per email (5 per hour).
  - Password hashing and verification, including the first computation of
    the login dummy hash, run on the blocking pool with at most
    `available_parallelism` running at once. A request that can't get a slot
    within 5 s gets `429` instead of queueing without bound.
  - The client address comes from the socket peer (`main.rs` now serves with
    connect info). IPv6 addresses are grouped by /64. `SCORMCRAFT_TRUST_PROXY=1`
    uses the last `X-Forwarded-For` entry, for deployments behind a proxy.
  - New error `ApiError::RateLimited` returns `429` with `Retry-After` and the
    new code `rate_limited` (`crates/api` `error_code::RATE_LIMITED`, the
    OpenAPI `ErrorCode` enum, the safety net in `middleware.rs`).
  - All limits are in `Config.limits` (`scormcraft_server::Limits`, `Rate`).
- **Tests:** `apps/server/tests/api.rs`: `logins_are_rate_limited_per_address`,
  `failed_logins_are_rate_limited_per_account`, `signups_are_rate_limited`,
  `password_hashing_is_bounded`, `forwarded_addresses_count_only_behind_a_trusted_proxy`.
  `apps/server/src/limit.rs` unit tests cover burst and refill, refunds,
  pruning and IPv6 grouping. `tests/openapi.rs` `error_codes_match_the_server`
  failed until the OpenAPI enum gained `rate_limited`. Before the fix no
  request could return `429`.
- **Verification (live):** 12 wrong logins for one email gave
  `401` ×10, then `429`. The correct password was then also `429` with
  `retry-after: 83`. 22 logins with different emails from one address gave
  `429` from the 21st request (the per-address budget includes earlier
  attempts).
- **Status:** Fixed. Residual: the limits are per process, so N instances
  allow N times the rate. Use a shared store if SCORMCraft is ever scaled out.

### MBK-002 (Medium): No security headers on API or studio responses
- **Approach:** ConfigFixer (header layer), plus Refactor so the studio can
  run under a CSP without `'unsafe-eval'`.
- **Fix:**
  - `apps/server/src/headers.rs` is the outermost layer, so every response
    gets `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY` and
    `Referrer-Policy: strict-origin-when-cross-origin`. Responses that set
    their own CSP keep it (asset downloads keep their sandbox policy).
  - API, error and `/healthz` responses get
    `default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'`.
  - Studio responses get a policy built from the studio's `index.html` when
    the router starts:
    `default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'sha256-<each inline script>'; style-src 'self' 'unsafe-inline'; img-src/media-src 'self' data: blob: https:; font-src 'self' data: https:; connect-src 'self'; frame-src https://www.youtube-nocookie.com https://player.vimeo.com; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`.
    The built `index.html` has one inline script (dx's toast helper), and it
    is allowed by hash, computed at startup so it follows the dx version.
    Inline styles are needed because scormcraft-render emits a `style` on every
    block. https media is allowed because course `MediaSrc` may be an https
    URL.
  - No `'unsafe-eval'`. Dioxus' `document::eval` compiles code with
    `new Function`. The studio used it indirectly through `document::Title`,
    and the player UI used it for media. `crates/player-ui/src/app.rs` now
    drives audio and video through web-sys (`HtmlAudioElement`,
    `HtmlMediaElement`). `document::Title` is gone from the studio and
    player-web, since `Dioxus.toml` already writes the same `<title>`.
- **Tests:** `apps/server/tests/api.rs` `every_response_carries_security_headers`
  checks API success and error responses, `/healthz`, the studio SPA fallback
  (hash present, no `'unsafe-eval'`, no inline-script allowance,
  `frame-ancestors 'none'`) and that downloads keep their sandbox.
  `headers.rs` unit tests cover script extraction and base64 against fixed
  vectors.
- **Verification (live, headless Chrome on 127.0.0.1 with every other host
  unresolvable):** the studio built by `dx build --platform web` was served by
  the fixed server. Login, the editor (text, image from `/media`, YouTube
  video, embed, shape) and Preview all rendered and ran. There were no
  `script-src`, `connect-src`, `img-src` or `frame-src` violations, and no
  eval violations. The only violation was the dev toast's
  `@import` of Google Fonts, which is blocked on purpose since it is a
  third-party request. The YouTube frames were not CSP-blocked; they failed
  only on DNS, which the test harness blocked. `curl` showed the headers on
  `/api/v1/me` and on studio routes.
- **Status:** Fixed. Notes:
  - Restart the server after rebuilding the studio, because the hash is
    computed at startup.
  - Debug dx builds also try a `/_dioxus` hot-reload websocket. That is
    harmless and unrelated to the CSP.
  - `apps/player-web` is not served by `scormcraft-server`, so its host must set
    headers. It no longer needs `'unsafe-eval'`.

### MBK-003 (Medium): Uploads buffered whole in memory, 512 MiB default
- **Approach:** Refactor (streaming through the store) and Hardener (limit
  enforced on the stream).
- **Fix:**
  - The `BlobStore` trait (`crates/store/src/blob.rs`) now streams. `put`
    copies from an `AsyncRead` into a temp file and renames it, and a failing
    source leaves nothing behind. `open` returns a reader and the length.
  - `AssetStore::create_asset` takes the data stream and `max_bytes`. Reading
    stops one byte past the limit. Too large is `StoreError::TooLarge`
    (`413 payload_too_large`) and empty is `422` at `/body`. In both cases
    the blob is deleted.
  - The upload handler takes the raw `Body` through `StreamReader`, and
    refuses a declared `Content-Length` over the limit before reading.
  - Downloads (`/assets/{id}/content`, `/media/{file}`) stream through
    `ReaderStream` with `Content-Length`.
  - The default limit drops from 512 MiB to 100 MiB (`SCORMCRAFT_MAX_UPLOAD_MB`
    to change it).
- **Tests:** `crates/store/tests/store.rs`
  `uploads_are_bounded_and_leave_nothing_when_refused` (over the limit, empty,
  and a source that fails mid-stream all leave no file).
  `apps/server/tests/api.rs` `uploads_stream_to_storage_and_stop_at_the_limit`
  (declared length, chunked without a length, empty, exactly at the limit,
  and the stored bytes stream back whole) and
  `the_default_upload_limit_is_100_mib`, which fails before the fix.
- **Verification (live):**
  - Server RSS was 14.4 MiB before. It peaked at 20.0 MiB while a 95 MiB
    upload and its download ran, and was 18.4 MiB after. By its code, the old
    handler held two copies of the body (about 190 MiB) for the same upload.
  - A 150 MiB upload was `413` both with `Content-Length` and chunked.
  - The download was byte-identical, and no `.partial` files were left.
- **Status:** Fixed. Residual: no per-tenant storage quota. Disk use is
  bounded per file, not per tenant. The pentest listed a quota as
  "consider", and it needs a product decision on the limits.

### MBK-004 (Low): Account enumeration via sign-up and member-add
- **Approach:** AuthFixer and Blueprint (an invitation model, so member-add
  has one behaviour for both cases).
- **Fix:**
  - `POST /tenants/{t}/members` with an email that has no account now stores
    an invitation (migration 4, `invitations` table) and answers the same
    `204` as for a registered email. The invitation becomes a membership
    when that email signs up within 30 days (`INVITATION_DAYS`), inside the
    sign-up transaction.
  - The rule "can't change someone above you" now covers invitations too.
    It can only reveal this tenant's own members and invitations.
  - A malformed email is `422 /email`, which is about format, not existence.
  - Sign-up still answers `409 already_exists` for a taken email. This is
    accepted residual risk, as the owner decided, and the MBK-001 per-address
    and per-email sign-up limits cap probing. The code says so where the
    error is produced.
- **Tests:** `apps/server/tests/api.rs`
  `adding_a_member_does_not_reveal_who_has_an_account` (identical status and
  body for registered and unregistered emails, and the invitee joins with the
  role on sign-up). It fails before the fix. `crates/store/tests/store.rs`
  `invitations_become_memberships_at_signup` (normalisation, role update,
  expiry, used up after sign-up).
- **Verification (live):** member-add for `bob@example.com` (registered) and
  `nobody@example.com` (not) returned identical `204` responses.
- **Status:** Fixed for member-add. Sign-up is accepted residual risk.
  Note: SCORMCraft has no email verification, so a membership granted by email
  trusts whoever signs up with that email. That was already true before; an
  invitation makes it automatic.

### MBK-005 (Low): `Embed` block renders unsanitised author HTML/JS
- **Approach:** InjectFixer (contain rather than sanitise, since embeds are
  live HTML by design) and ConfigFixer (a per-embed policy).
- **Fix:** `crates/render/src/components/content.rs` puts a
  `<meta http-equiv="Content-Security-Policy">` with `EMBED_CSP` ahead of the
  author's HTML. The first policy wins, and later markup can only add to it.
  - The policy allows inline and https scripts, styles, https/data media and
    https frames.
  - It sets `connect-src 'none'`, `form-action 'none'` and `base-uri 'none'`.
  - The sandbox drops `allow-forms` and keeps `allow-scripts allow-popups`.
    There is still no `allow-same-origin`.

  A phishing form now has nowhere to send what it collects. An embed that
  needs the network should frame its provider's page.
- **Tests:** `crates/render/tests/ssr.rs` `renders_safely` checks the
  sandbox, that the policy comes first in `srcdoc`, and its key directives.
  The pinned fixture `every_block_kind.html` was re-blessed. The diff is
  exactly the embed line.
- **Verification (headless Chrome):**
  - In a plain player page the embed's script ran. `fetch()` was refused by
    `connect-src 'none'` and form submission was refused for lack of
    `allow-forms`.
  - Inside the studio, the embed frame inherits the studio policy, so its
    inline script is blocked and the static HTML renders.
- **Status:** Fixed.
  - Client-visible change: embed scripts no longer run in the studio canvas
    or preview, only in a published player. Embeds can't use
    `fetch`/XHR/WebSocket or submit forms.
  - "Surface in the UI" was not done: the studio has no embed editor yet
    (embeds arrive only through imports), so there is nowhere to show it. Add
    the warning when that inspector is built.

### MBK-006 (Low): Session cookie not `Secure` by default
- **Approach:** AuthFixer and Hotfix.
- **Fix:**
  - `Config::default().secure_cookies` is now `true`, and
    `SCORMCRAFT_SECURE_COOKIES` defaults to `1`. Only `0` turns it off, and the
    server logs a warning if it is off on a non-loopback address.
  - The logout clear-cookie carries the same attributes, from one builder.
  - Browsers accept `Secure` cookies from `http://localhost` and
    `http://127.0.0.1`, so local development keeps working. This was
    verified with Chrome. Safari users on plain HTTP set `0`, which the
    README documents.
- **Tests:** `apps/server/tests/api.rs` `session_cookies_are_secure_by_default`
  (sign-up and logout cookies; only an explicit opt-out drops it). It fails
  before the fix.
- **Verification (live):** the sign-up `Set-Cookie` ended `; Secure`. The
  headless-Chrome sign-in over `http://127.0.0.1` stored it and the editor
  loaded.
- **Status:** Fixed.

### MBK-007 (Low): `immutable` cache on path-addressed `/media/{file}`
- **Approach:** ConfigFixer and Hotfix.
- **Fix:**
  - `/media/{file}` is now `Cache-Control: private, no-cache` with
    `ETag: "<asset id>"`, and a matching `If-None-Match` (including `*` and
    weak tags) gets `304` with no body. Every upload gets a fresh id and an
    asset's bytes never change, so the id is a sound validator.
  - `/assets/{id}/content` keeps `immutable` and also gets the ETag.
- **Tests:** `apps/server/tests/api.rs`
  `media_by_path_is_revalidated_and_content_by_id_is_immutable`. It fails
  before the fix.
- **Verification (live):** `200` with `cache-control: private, no-cache` and
  an etag, then `304 Not Modified` on `If-None-Match`.
- **Status:** Fixed.

### MBK-008 (Low): Last-owner self-demotion; orphan user on sign-up
- **Approach:** Blueprint (store-level invariants, as the owner decided) and
  Refactor.
- **Fix:**
  - `UserStore::add_member` refuses to demote a tenant's last owner. It
    returns `422 invalid` at `/role` with "the organisation's last owner can't
    be demoted; make someone else owner first". The owner count and the write
    run in one transaction, so two owners demoting each other can't both
    succeed. There is no member-removal path yet; when one is added it must
    keep the same check.
  - Sign-up is `UserStore::create_account`: one transaction that writes the
    user, a tenant at the first free slug of those offered (`ON CONFLICT DO
    NOTHING`), the owner membership and redeemed invitations. Any failure,
    including `StoreError::NoFreeSlug`, keeps nothing.
- **Tests:**
  - `crates/store/tests/store.rs` `a_failed_signup_keeps_nothing` (forces
    slug exhaustion after the user insert, then shows no orphan exists and
    the email can sign up again).
  - `crates/store/tests/store.rs` `the_last_owner_cannot_be_demoted`.
  - `apps/server/tests/api.rs` `an_organisation_keeps_its_last_owner`, which
    fails before the fix.
- **Verification (live):** an owner demoting themselves got the `422` above.
  The orphan path can't be forced from outside, so it is verified by the
  store test.
- **Status:** Fixed.

### MBK-009 (Low): Cross-tenant course-id existence oracle
- **Approach:** Blueprint (schema).
- **Decision:** scope course-id uniqueness to the tenant. The alternatives
  either still leak or break things:
  - Answering a cross-tenant collision with `409` (the old behaviour) is the
    oracle itself.
  - Minting a fresh id on collision changes the response's id, which is still
    an oracle, and breaks the documented idempotent create (a replay is
    `409`).
  - Ignoring client ids always breaks that same contract.

  Course ids are also not always secret UUIDs: a prototype import keeps its
  file's id. So with global uniqueness, the first tenant to import a shared
  file blocked every other tenant from importing it, and could squat ids
  from public files. Per-tenant keys fix the oracle and that denial of
  service.
- **Fix:** migration 5 (`crates/store/src/db.rs`, appended; shipped
  migrations untouched) rebuilds `courses`, `course_revisions` and
  `course_slides` keyed by `(tenant_id, id)`, with composite foreign keys,
  copying every row. Every course query in `crates/store/src/courses.rs` is
  tenant-scoped. A create collides only with the caller's own tenant's
  course, live or soft-deleted. That keeps the replay `409`, and the caller
  can see its own course anyway.
- **Tests:**
  - `crates/store/src/db.rs` `per_tenant_course_ids_keep_existing_rows`
    builds a schema-3 database with a course, two revisions and a slide row,
    migrates it, then checks the data, that no old tables are left, and
    `PRAGMA foreign_key_check`.
  - `crates/store/tests/store.rs` `course_ids_are_unique_per_tenant`.
  - `apps/server/tests/api.rs` `course_ids_do_not_leak_across_tenants`,
    which fails before the fix.
- **Verification (live):** a second tenant created a course with the same id
  (`201`). A replay in the first tenant was `409` with "this organisation
  already has a course with that id".
- **Status:** Fixed.

### MBK-010 (Low): `/validate` is an untenanted CPU lever
- **Approach:** Hardener.
- **Fix:** `/validate` is rate-limited per user (default 30 per minute),
  through the MBK-001 limiter. A `429` is documented in OpenAPI.
- **Tests:** `apps/server/tests/api.rs` `validate_is_rate_limited_per_user`.
- **Verification (live):** 32 calls returned `200` ×30, then `429`.
- **Status:** Fixed.

## Client-visible changes
| Change | Where recorded |
|---|---|
| New error code `rate_limited` (`429`, `Retry-After`) on login, signup and `/validate` | `crates/api` `error_code`, `openapi.json`, README error table |
| Member-add accepts unregistered emails (invitation, joins on sign-up within 30 days); same `204` either way | `AddMemberRequest` docs, `openapi.json`, README |
| Demoting the last owner is `422 invalid` at `/role` | `openapi.json`, README |
| Course ids are unique per tenant; `409 already_exists` only for the caller's own tenant | `openapi.json`, README |
| Upload limit 100 MiB by default (`SCORMCRAFT_MAX_UPLOAD_MB`); empty upload is `422` at `/body` | `openapi.json`, README |
| `/media/{file}` is `no-cache` with `ETag`/`304`; downloads carry `ETag` | `openapi.json`, README |
| Session cookie `Secure` by default (`SCORMCRAFT_SECURE_COOKIES=0` to opt out) | README |
| Security headers and CSP on every response | README |
| Embed scripts run only in published players, not in the studio; embeds can't connect or submit forms | README, `EMBED_CSP` docs |
| `SCORMCRAFT_TRUST_PROXY` for rate limiting behind a proxy | README |

Library-level changes:
- `scormcraft_store`: `BlobStore::put`/`open` (streaming, replacing
  `put(&[u8])`/`get`), `AssetStore::create_asset(.., data, max_bytes, ..)`,
  `open_asset`/`open_asset_by_path` (replacing `read_asset*`),
  `NewAsset.bytes` removed, `UserStore::create_account`/`invite`/`invitation_role`,
  `StoreError::TooLarge`/`NoFreeSlug`.
- `scormcraft_server`: `Config.limits`/`trust_proxy`, `Limits` and `Rate`.
- `scormcraft_render`: `components::EMBED_CSP`.

The studio client needed no code change. It shows `message`, which carries
the wait for `429`.

## Dependencies
No new crates. `apps/server` now depends directly on three crates that were
already in the build graph:
- `tokio-util` (`io`) and `http-body-util`, through axum/hyper, for
  `StreamReader`/`ReaderStream`. `http-body-util` moved from dev to normal
  dependencies.
- `sha2`, through `scormcraft-auth`, for CSP script hashes.

Base64 for the hashes is a short function with tests rather than another
crate. `crates/player-ui` gained web-sys features and dropped the now-unused
`serde_json`.

## Verification
- [x] All fixes applied (10/10; the MBK-004 sign-up half is accepted residual by owner decision)
- [x] No regressions: `cargo test --workspace --exclude scormcraft-studio --exclude scormcraft-player-web` passes 161 tests (was 135); `cargo clippy --workspace --all-targets ... -D warnings` is clean; `cargo build` and `cargo clippy -D warnings` of `scormcraft-studio` and `scormcraft-player-web` for `wasm32-unknown-unknown` are clean; `dx build --platform web` of the studio succeeds and runs under the new CSP
- [ ] Black Team re-verified (requested)
- [x] Score: 10/10 findings remediated (100%)

## Not fully closed, and why
- **MBK-004, sign-up:** must say an email is taken. Accepted residual,
  capped by the sign-up rate limits.
- **MBK-003, per-tenant quota:** not built. It needs limits that are a
  product decision. Memory exhaustion, the finding itself, is closed.
- **MBK-005, UI warning:** there is no embed editor to put it in yet.
- **MBK-001:** limits are per process.
- **player-web:** not served by scormcraft-server, so its host sets headers.

## Final Status
COMPLETE. Black Team re-verification requested.

## Follow-up, 2026-10-26: MBK-011 and a second review

**MBK-011 (invitation claimed by whoever signs up with the address): fixed.**
Signing up no longer takes up invitations. Every invitation (an address with
an account or without) carries a single-use 256-bit token, kept hashed
(migration 9), and is emailed as a link, `/invite#<token>`. The token sits
after the `#`, so it never reaches a server, its logs or a `Referer`. The
invitee joins by opening the link signed in with the invited address
(`POST /api/v1/invitations/accept`, the token in the body); another account
gets `422`, a spent, withdrawn, replaced or expired link `404`. Inviting
again sends a new link and kills the old one. Because everyone is invited
the same way, the answer is identical whether or not the address has an
account, which also closes the MBK-004 residual for member-add. Changing a
current member's role stays immediate. Store, API and e2e tests cover it.
Invitations made before migration 9 have no token and must be sent again.

A second read-only review (same day) found, and these are now fixed:
- `%Name%` text substitution escaped `< > &` but not quotes, so a variable
  inside a link's address could end the attribute (script in exported
  packages, which have no CSP). Values are now escaped for attributes.
- Open sign-up made SCORMCraft a mail relay: review links and invitations are
  now limited to 20 emails an hour per user, 200 a day per organisation and
  5 a day per recipient.
- Imports (courses, theme packs) buffered up to hundreds of MB with no rate
  or concurrency limit: now 10 a minute per user
  (`SCORMCRAFT_IMPORTS_PER_MINUTE`) and two unpacking at once.
- A review link could fetch any media file of its organisation: now only
  the files its course uses.
- The reviewer's page URL (`/review/<token>`) was logged with its token:
  now redacted like the API's.
