<p align="center">
  <img src="docs/brand/banner.png" alt="SCORMCraft: Leave Articulate. Keep every course." width="900">
</p>

# SCORMCraft

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

**Leave Articulate. Keep every course.** SCORMCraft is a free, open-source
eLearning authoring tool, an alternative to Storyline and Articulate 360. Build
interactive courses with slides, quizzes, branching, layers and animation in a
design-tool-style studio, import your existing Storyline, PowerPoint and SCORM
content, and publish to SCORM 1.2, SCORM 2004, xAPI and plain HTML. Your
courses stay yours: open formats, no subscription, no lock-in.

Website: <https://tryscormcraft.com>

## Download

Get the latest Mac (`SCORMCraft.dmg`), Windows (`.msi`) and Linux (`.deb`,
`.AppImage`) builds from the
[Releases page](https://github.com/jasonsutter87/scormcraft/releases).

## Build from source

You need a recent stable Rust toolchain. The desktop app and the web player use
the [Dioxus CLI](https://dioxuslabs.com) (`dx`, version 0.7.10) and the
`wasm32-unknown-unknown` target.

```sh
cargo build --workspace
cargo test --workspace

# The player that exported courses ship (needed to export or run the app):
(cd apps/player-web && dx build --platform web --profile player)

# The Mac app: target/mac/SCORMCraft.app (add --dmg for SCORMCraft.dmg)
sh apps/studio/macos/bundle.sh

# Windows and Linux packages
(cd apps/studio && dx bundle --desktop --release --no-default-features --features desktop)
```

Settings are `SCORMCRAFT_*` environment variables (listed below). The old
`PODIUM_*` names, from before the project was renamed, are still read when the
new name is not set. An existing Podium data folder and `podium.db` are moved
to the SCORMCraft names the first time the new app starts.

Design notes and the roadmap are in [ARCHITECTURE.md](ARCHITECTURE.md). To
report a security problem, see [SECURITY.md](SECURITY.md). SCORMCraft is
[MIT licensed](LICENSE); bundled fonts are listed in [NOTICE](NOTICE).

## Status

Phase 1 (foundation) is in place:

- `crates/core`: the course data model and its validation
- `crates/store`: libSQL storage for tenants, users, courses (with full
  revision history) and assets
- `crates/auth`: roles, Argon2id passwords and session tokens
- `apps/server`: the HTTP API
- `crates/lectern-import` and `apps/cli`: Lectern import and validation

Phase 2 (runtime) is in place:

- `crates/player`: the course engine. It is deterministic with no I/O;
  inputs go in and effects come out.
- `crates/render`: CSS, HTML sanitising, animation and Dioxus components,
  shared with the future studio canvas
- `apps/player-web`: the browser player (WebAssembly)

Phase 3 (studio) has its first working version:

- `crates/edit`: edits as invertible ops, with undo/redo
- `crates/player-ui`: the player UI, shared by `player-web` and the studio
- `apps/studio`: sign in, course library, and the editor (outline, canvas,
  inspector, undo/redo, autosave, preview)

Publishing and the `.story`/`.pptx` importers are next.

## Running

```sh
cargo run -p scormcraft-server          # serves on 127.0.0.1:8080
```

The server has accounts, organisations and sign-in. The [Mac app](#mac-app) (desktop) has
none: one person, one computer. Review works differently in each (see [Review](#review)).

| Variable | Default | Meaning |
|---|---|---|
| `SCORMCRAFT_ADDR` | `127.0.0.1:8080` | listen address |
| `SCORMCRAFT_DB` | `scormcraft.db` | SQLite file path, or a `libsql://` URL for a hosted database such as Turso (build with `cargo build --release -p scormcraft-server --features remote`) |
| `SCORMCRAFT_DB_TOKEN` | none | auth token for a hosted database |
| `SCORMCRAFT_MEDIA_DIR` | `media` | where uploaded files are stored |
| `SCORMCRAFT_MAX_UPLOAD_MB` | `100` | largest upload, in MiB; uploads stream to disk, so this bounds disk per file, not memory |
| `SCORMCRAFT_SECURE_COOKIES` | `1` | the session cookie is `Secure`; set `0` only to serve plain HTTP in development to a browser that refuses `Secure` cookies on `http://localhost` (Safari). The server warns if it is off on a non-loopback address |
| `SCORMCRAFT_STUDIO_DIR` | none | built studio files to serve at `/` (see below) |
| `SCORMCRAFT_TRUST_PROXY` | `0` | set to `1` only behind a reverse proxy that sets `X-Forwarded-For`; rate limits then key on its last entry instead of the socket address |
| `STRIPE_SECRET_KEY` | none | charge through Stripe (see Billing below); without it nothing is charged |
| `STRIPE_WEBHOOK_SECRET` | none | the signing secret of the Stripe webhook that calls `/api/v1/billing/webhook` |
| `SCORMCRAFT_TRIAL_DAYS` | `7` | a new organisation's free trial |

## Billing

With `STRIPE_SECRET_KEY` set, every organisation gets a free trial
(`SCORMCRAFT_TRIAL_DAYS`), then an owner chooses a plan on Stripe's checkout page
from the studio's **Billing** page: Solo, for one person, or Team, per seat.
A seat is an owner, admin or contributor with access; reviewers and viewers
are free, and the Team plan's seat count follows the Team page. Stripe reports
the subscription to `POST /api/v1/billing/webhook`, signed with
`STRIPE_WEBHOOK_SECRET`. An organisation whose trial ended without a plan, or
whose plan stopped, is read-only: changing courses, assets, themes or review
links answers `402`, while viewing, exporting and commenting still work.

In Stripe, give the two monthly prices the lookup keys `scormcraft_solo_monthly`
and `scormcraft_team_seat_monthly`, and point a webhook at
`https://<your server>/api/v1/billing/webhook` with the events
`customer.subscription.created`, `customer.subscription.updated`,
`customer.subscription.deleted`, `checkout.session.completed`,
`invoice.paid` and `invoice.payment_failed`. Locally, `stripe listen
--api-key "$STRIPE_SECRET_KEY" --events <those events, comma-separated>
--forward-to 127.0.0.1:8080/api/v1/billing/webhook` prints a webhook secret to
use (`--api-key` makes it listen to the same account the key charges). `./play.sh` reads the keys from `play-data/billing.env` if it exists.

## Browser player

The player builds to WebAssembly with the Dioxus CLI. On this machine the
Homebrew `rustc` comes first on `PATH`, so put rustup's toolchain (which has
the `wasm32-unknown-unknown` target) first for web builds:

```sh
rustup target add wasm32-unknown-unknown
cargo install dioxus-cli --version 0.7.10 --locked
cd apps/player-web
PATH=$HOME/.cargo/bin:$PATH dx serve        # dev server with reload
PATH=$HOME/.cargo/bin:$PATH dx build --platform web
```

The built page loads `course.json` from its own directory, or a same-origin
relative path given as `?course=other.json`. Media paths resolve against the
course file's directory.

## Studio

The studio is served by `scormcraft-server` from the API's own origin, so the
session cookie and CSRF protection work without cross-origin setup:

```sh
cd apps/studio && PATH=$HOME/.cargo/bin:$PATH dx build --platform web && cd ../..
SCORMCRAFT_STUDIO_DIR=target/dx/scormcraft-studio/debug/web/public cargo run -p scormcraft-server
# open http://127.0.0.1:8080
```

For live reload, run `scormcraft-server` on :8080 and `dx serve` in `apps/studio`;
`Dioxus.toml` proxies `/api` to the server.

Every response carries `X-Content-Type-Options: nosniff`, `X-Frame-Options:
DENY`, `Referrer-Policy: strict-origin-when-cross-origin` and a
Content-Security-Policy. The studio's policy allows its own scripts,
WebAssembly, the inline scripts of its `index.html` by hash (read at startup,
so restart the server after rebuilding the studio), inline styles, https
media and the YouTube/Vimeo players; it does not allow `eval`, so studio code
must not use `document::eval`. An `Embed` block's frame inherits that policy,
so embedded scripts run in a published player but not in the studio; in
every host an embed also runs under its own policy (no network connections,
no form submission).

## Mac app

The same studio also builds as a native Mac app: a window of its own with the
SCORMCraft server running inside it, in-process (no network port), its data in
`~/Library/Application Support/SCORMCraft` (`SCORMCRAFT_DATA_DIR` to change it):

```sh
PATH=$HOME/.cargo/bin:$PATH cargo run -p scormcraft-studio --no-default-features --features desktop
apps/studio/macos/bundle.sh [--with-voice] [--dmg] [--install]   # target/mac/SCORMCraft.app
```

There is no sign-in in the Mac app: one person on one computer, so it opens
straight to your courses. On first start it makes a local profile ("My courses");
if the database already holds one user (say, migrated data) it uses that user, and
if it holds several it uses the one with the most courses, never preferring an
account whose email ends in `.local` or `.invalid` over a real one (nothing is
deleted or changed). Accounts, organisations, teams, invitations and billing
belong to the self-hosted server (`scormcraft-server`), which still requires
sign-in, and the web studio it serves.

The bundle carries the player its exports ship; `--with-voice` adds the
speech model (and voiceover generation needs `brew install espeak-ng`);
`--install` copies it to `/Applications`. It is
signed ad hoc, for this Mac. How the two builds share their code is in
[decision 0006](docs/decisions/0006-mac-app.md). The app is tested end to end
by `e2e/desktop` (`python3 e2e/desktop/test_app.py`, after a debug build), which
drives it through a script bridge that only development builds have.

## Review

Two ways to get comments from people who don't use SCORMCraft.

**In the Mac app: a review file.** The app has no network port, so reviewers
can't open a link to it. Instead, in the editor's Review pane, **Review file**
tab:

1. **Share for review…** saves a review copy of the course as a zip (or
   **Save as folder…**). It is the HTML website export plus a small review layer,
   and holds only the course and the player: no database, session or other
   course. Email it or put it on a drive. Reviewers unzip it and open
   `index.html`: no account, internet or server, and no network requests. A
   **Leave a comment** button asks for their name once, then lets them comment
   on any slide, optionally pinned to a spot. Comments stay in the browser
   (localStorage, per course and version) until **Export comments** saves a
   small JSON file, `scormcraft-review-<name>.json`, which they send back.
2. **Import review comments…** reads that file into the course. The comments
   appear in the same Review pane, on the right slides, marked as the reviewer's.
   Importing the same file twice adds nothing. A file for another course is
   refused; if the course has changed since the copy was made you get a warning
   and the comments are still imported (a comment on a slide that was deleted
   is skipped and counted). The file is treated as untrusted: at most 1 MiB and
   500 comments, a strict format, control characters removed, and text is only
   ever shown as text.

The comments file (`format: "scormcraft-review"`, `version: 1`):

```json
{ "format": "scormcraft-review", "version": 1,
  "course": { "id": "<course id>", "revision": 3, "title": "Safety 101" },
  "reviewer": { "name": "Priya" },
  "exportedAt": "2026-01-02T03:04:05.000Z",
  "comments": [
    { "id": "b87002d5", "slideId": "<slide id>", "x": 0.3, "y": 0.4,
      "text": "Typo in the title", "createdAt": "2026-01-02T03:00:00.000Z" } ] }
```

`slideId`, `x` and `y` may be `null` (a comment on the whole course, or on a
slide without a pin); `x` and `y` are fractions of the slide.

Opening a page from `file://` is restricted by browsers: Chromium won't run
module scripts or fetch files from there. The review copy works around it by
loading the player as a classic script and carrying the two files the player
fetches (the course and the player's WebAssembly) in
`scormcraft-review/data.js`; pictures, audio and video load as ordinary files.
It was tried from `file://` in Chromium. If another browser still refuses, serve
the folder from any web host (or `python3 -m http.server`) and it works the same.

**On a self-hosted server: review links.** `scormcraft-server` keeps its
link-based review: an author or admin makes one link per reviewer in the
Review pane (**Reviewers** tab), emailed if the server can send email. The
reviewer needs no account, and comments arrive live.

## CLI

```sh
cargo run -p scormcraft-cli -- validate course.json
cargo run -p scormcraft-cli -- import lectern-course.json -o scormcraft-course.json
```

`import` prints a note for every change it made to turn a Lectern file into a
valid SCORMCraft course.

## API

The API is versioned in the path: everything lives under `/api/v1`, and a
breaking change will ship as `/api/v2` beside it. The machine-readable
description is [`apps/server/openapi.json`](apps/server/openapi.json), also
served at `GET /api/v1/openapi.json`; a test fails if it and the router
disagree.

All routes are JSON except file uploads and downloads. Authenticate with
`Authorization: Bearer <token>`. Browsers can use the `scormcraft_session` cookie
instead; with the cookie, requests that change data must also send an
`x-scormcraft-csrf` header. Property names are camelCase, ids are UUIDs and
timestamps are RFC 3339 in UTC. Every response carries an `x-request-id`
(send your own to correlate; it appears in the server log).

Paths below are relative to `/api/v1`; `{t}` is a tenant id.

| Method | Path | |
|---|---|---|
| POST | `/auth/signup` | create a user and their organisation; `201` with a session |
| POST | `/auth/login` | start a session |
| POST | `/auth/logout` | end the session |
| GET | `/me` | current user and their tenants |
| POST | `/validate` | check a course without saving it |
| GET, POST | `/tenants/{t}/courses` | list (paged), create (`201` + `Location`) |
| GET, PUT, DELETE | `/tenants/{t}/courses/{c}` | read, save the whole document (send the `revision` you edited), delete |
| GET | `/tenants/{t}/courses/{c}/revisions[/{n}]` | revision history (paged), one revision's document |
| GET | `/tenants/{t}/courses/{c}/slides` | slide index |
| POST | `/tenants/{t}/import/lectern` | import a Lectern course file |
| GET, POST | `/tenants/{t}/assets` | list (paged), upload (raw body, `Content-Type`, `?name=`) |
| GET, DELETE | `/tenants/{t}/assets/{a}` | metadata, delete |
| GET | `/tenants/{t}/assets/{a}/content` | the file (cached as immutable: an id names one upload) |
| GET | `/tenants/{t}/media/{file}` | the same file by its course-relative path `media/{file}` (`no-cache`, revalidated by `ETag`) |
| GET | `/tenants/{t}/billing` | the plan and where it stands (`off`, `trial`, `active`, `pastDue`, `lapsed`) |
| POST | `/tenants/{t}/billing/checkout`, `/tenants/{t}/billing/portal` | a Stripe page to send the owner to |
| POST | `/tenants/{t}/members` | add someone by email with a role, or change their role; an email with no account yet is invited and joins when it signs up (within 30 days), and the answer doesn't say which happened; the last owner can't be demoted |
| GET | `/openapi.json` | this API, as OpenAPI 3.1 |

Lists return `{ "items": [...], "nextCursor": "..." | null }`, newest first.
`?limit=` is 1 to 200 (default 50); pass `nextCursor` back as `?cursor=`
until it is `null`. Cursors are opaque and stay valid when rows are added or
deleted between requests.

Errors share one shape, whatever produced them (a handler, a bad path
parameter, a wrong method, an oversized body):
`{ "error": "<code>", "message": "...", "issues": [...] }`. Branch on
`error`, never on `message`:

| Status | `error` | When |
|---|---|---|
| 400 | `malformed` | the request couldn't be parsed: bad JSON, a bad id or number in the path or query |
| 401 | `unauthorized` | no session, or it expired (`WWW-Authenticate: Bearer`) |
| 401 | `invalid_credentials` | login with a wrong email or password |
| 403 | `forbidden` | your role doesn't allow it |
| 403 | `csrf_required` | a cookie-authenticated write without `x-scormcraft-csrf` |
| 404 | `not_found` | no such resource, route, or a tenant you aren't a member of |
| 405 | `method_not_allowed` | the path exists, the method doesn't (`Allow` lists the right ones) |
| 409 | `conflict` | a save over a stale revision; `currentRevision` is the latest |
| 409 | `already_exists` | an email that is taken, or a course id this tenant already has (ids are unique per tenant) |
| 402 | `payment_required` | the organisation's trial or plan has ended, so it is read-only; or the Solo plan is full |
| 413 | `payload_too_large` | body over the limit |
| 415 | `unsupported_media_type` | a JSON route called without `Content-Type: application/json` |
| 422 | `invalid` | parsed but wrong; `issues[].path` is a JSON pointer (`""` for the whole body) |
| 429 | `rate_limited` | too many requests; wait the seconds in `Retry-After` |
| 500 | `internal` | a server bug; quote the `x-request-id` |

Login, signup and `/validate` are rate-limited in the server process:
login per client address and, for failed attempts, per email; signup per
address and per email; `/validate` per user. Password hashing runs on a
bounded number of threads, and a request that can't get one within a few
seconds is also `429`.

A failed Lectern import is a `422 invalid` that also carries `notes`: what
the importer changed before giving up, which usually explains the issues.

## Development

The studio builds three ways: for the browser (WebAssembly), as the Mac app
(`--features desktop`), and natively for its tests. Check all three:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo clippy -p scormcraft-studio --no-default-features --features desktop --all-targets
PATH=$HOME/.cargo/bin:$PATH cargo build -p scormcraft-studio -p scormcraft-player-web --target wasm32-unknown-unknown
```

Before changing the course JSON, the SQL schema or the player's resume
state, read "Long-lived formats" in [ARCHITECTURE.md](ARCHITECTURE.md).
