# Developing SCORMCraft

Everything about building, running and changing SCORMCraft: the crates, the
server, the studio, the player, the CLI and the API. For how changes are
proposed and merged, see [CONTRIBUTING.md](../CONTRIBUTING.md).

## Build from source

You need a recent stable Rust toolchain. The desktop app and the web player use
the [Dioxus CLI](https://dioxuslabs.com) (`dx`, version 0.7.10) and the
`wasm32-unknown-unknown` target.

```sh
cargo build --locked --workspace
cargo test --locked --workspace

# The player that exported courses ship (needed to export or run the app):
(cd apps/player-web && dx build --platform web --profile player --debug-symbols false --locked)

# The Mac app: target/mac/SCORMCraft.app (add --dmg for SCORMCraft.dmg)
sh apps/studio/macos/bundle.sh

# Windows and Linux packages
(cd apps/studio && dx bundle --desktop --release --locked --no-default-features --features desktop)
```

Settings are `SCORMCRAFT_*` environment variables (listed below). The old
`PODIUM_*` names, from before the project was renamed, are still read when the
new name is not set. An existing Podium data folder and `podium.db` are moved
to the SCORMCraft names the first time the new app starts.

Design notes and the roadmap are in [ARCHITECTURE.md](../ARCHITECTURE.md). To
report a security problem, see [SECURITY.md](../SECURITY.md). SCORMCraft is
[MIT licensed](../LICENSE); bundled fonts are listed in [NOTICE](../NOTICE).

## Status

Phase 1 (foundation) is in place:

- `crates/core`: the course data model and its validation
- `crates/store`: libSQL storage for tenants, users, courses (with full
  revision history) and assets
- `crates/auth`: roles, Argon2id passwords and session tokens
- `apps/server`: the HTTP API
- `apps/cli`: course validation

Phase 2 (runtime) is in place:

- `crates/player`: the course engine. It is deterministic with no I/O;
  inputs go in and effects come out.
- `crates/render`: CSS, HTML sanitising, animation and Dioxus components,
  shared with the future studio canvas
- `apps/player-web`: the browser player (WebAssembly)

Phase 3 (studio) has its first working version:

- `crates/handoff`: a course as a project for another tool, `.pptx` or
  `.story`. It works out where a browser would put everything, then writes
  plain objects. No Storyline has opened its `.story` files yet; the format is
  known only from files Storyline saved, so test a change by importing the
  result again, and keep to the elements and attributes seen in such files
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
| `SCORMCRAFT_DB` | `scormcraft.db` | SQLite file path |
| `SCORMCRAFT_MEDIA_DIR` | `media` | where uploaded files are stored |
| `SCORMCRAFT_MAX_UPLOAD_MB` | `100` | largest upload, in MiB; uploads stream to disk, so this bounds disk per file, not memory |
| `SCORMCRAFT_MAX_IMPORT_MB` | `100` | largest course file to import (Storyline, SCORM, PowerPoint), in MiB, up to `1024`; files wait in the temporary folder (`TMPDIR`) while they arrive, at most two at a time for each person, and are held in memory while they convert. The desktop app uses `1024` |
| `SCORMCRAFT_SECURE_COOKIES` | `1` | the session cookie is `Secure`; set `0` only to serve plain HTTP in development to a browser that refuses `Secure` cookies on `http://localhost` (Safari). The server warns if it is off on a non-loopback address |
| `SCORMCRAFT_SIGNUP` | `closed` | who may create an account. Closed (the default): the first account becomes the owner, then only people with an invitation can join. `open` lets anyone who can reach the server sign up |
| `SCORMCRAFT_STORAGE_QUOTA_GB` | `10` | storage one organisation may use for media, imports, saved revisions and the places of learners sent by an LMS together; `0` for no limit. Past it, uploads, imports and saves are refused with a "storage full" error |
| `SCORMCRAFT_IMPORT_TIMEOUT_SECS` | `120` | seconds one course file may take to convert; then the import is stopped and the author is told. The desktop app uses `600` |
| `SCORMCRAFT_UPLOADS_PER_MINUTE` | `60` | single-file uploads one user may make a minute (imports have `SCORMCRAFT_IMPORTS_PER_MINUTE`) |
| `SCORMCRAFT_HEADER_TIMEOUT_SECS` | `15` | longest a client may take to send a request's headers; also how long an idle connection is kept between requests |
| `SCORMCRAFT_BODY_TIMEOUT_SECS` | `30` | longest a request body may go without sending anything (a large upload on a slow link is fine: the clock restarts on each chunk); `0` turns it off |
| `SCORMCRAFT_MAX_CONNECTIONS` | `512` | connections open at once; more wait to be accepted. Keep it below the process's open-file limit (`ulimit -n`, often 1024) |
| `SCORMCRAFT_MAX_CONNECTIONS_PER_IP` | `64` (`0` with `SCORMCRAFT_TRUST_PROXY=1`) | connections one address may hold at once; `0` is no limit. A browser opens up to seven while a course loads, so for a class behind one address set it to seven for each learner |
| `SCORMCRAFT_WRITE_TIMEOUT_SECS` | `30` | a client that stops reading its response for this long is disconnected |
| `SCORMCRAFT_MIN_BODY_RATE` | `1024` | slowest accepted request body, bytes a second, after a 10 s allowance; `0` turns it off |
| `SCORMCRAFT_REVISIONS_KEEP` | `100` | saved revisions kept per course; `0` keeps every one. Applies to the desktop app too |
| `SCORMCRAFT_REVISIONS_DAILY_DAYS` | `90` | beyond those, the last save of each day is kept for this many days. A revision that is named, or that a review link or comment points at, is always kept |
| `SCORMCRAFT_STUDIO_DIR` | none | built studio files to serve at `/` (see below) |
| `SCORMCRAFT_TRUST_PROXY` | `0` | set to `1` only behind a reverse proxy that sets `X-Forwarded-For`; rate limits then key on its last entry instead of the socket address |

### Running a public server

A server people reach over the internet needs a little more than `cargo run`:

- **Memory: 4 GB RAM minimum.** Importing a PowerPoint, Storyline or SCORM file unpacks it in memory,
  and a large one takes a good part of a gigabyte; two imports can run at once. A 2 GB host can be
  killed by the operating system under a large import.
- **Put a reverse proxy in front** (Caddy, nginx, or a cloud load balancer) to terminate HTTPS and
  to add what a general-purpose proxy does better: request size limits, its own header and body
  timeouts, access logs, and a connection limit per client address. Set `SCORMCRAFT_TRUST_PROXY=1`
  only then, and make the proxy set `X-Forwarded-For`. It must also pass
  WebSockets on, or people don't see who else is in a course (see [live.md](live.md)). The server has its own header and body
  timeouts and a connection cap, so it is not defenceless without one, but it is not meant to face
  the internet alone.
- **Sign-up is closed by default.** The first person to sign up becomes the owner of the first
  organisation; after that people join by invitation (an owner or admin invites them from the
  members page, and the person opens the emailed link). The invited address may make its account
  even though sign-up is closed. Set `SCORMCRAFT_SIGNUP=open` only if anyone should be able to create
  an account.
- **Storage** is capped per organisation (`SCORMCRAFT_STORAGE_QUOTA_GB`, 10 GB by default), counting
  media, imports, saved revisions and the places of learners sent by an LMS. Old revisions are pruned (see below), which also frees room.
  Authors who fill it don't stop learners, who have the same room again: plan the disk for twice
  (organisations x quota), and put the database and the media folder on a disk
  you monitor.
- **Revisions**: the newest 100 saves of each course are kept, plus the last save of each day for
  90 days, plus any named revision or one a review link points at. Change it with
  `SCORMCRAFT_REVISIONS_KEEP` and `SCORMCRAFT_REVISIONS_DAILY_DAYS` (`0` keeps every revision).
  Pruning runs at start-up and then hourly, so a database from an earlier version is trimmed on
  its first start.
- **Email** (`SCORMCRAFT_SMTP_URL`, `SCORMCRAFT_MAIL_FROM`) is needed for invitation and review links to
  be sent; without it the links are shown to the person who made them.
- Run the server as an ordinary user, with `LimitNOFILE` raised above `SCORMCRAFT_MAX_CONNECTIONS`
  if the service manager sets a low one, and keep `SCORMCRAFT_SECURE_COOKIES` at `1`.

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

## Skins

A skin changes how the studio itself looks (not course slides, which have their
own themes). The code is `apps/studio/src/skin`: `mod.rs` (the model, the five
built-ins, CSS generation, reading files), `color.rs` (colour maths and
contrast), `store.rs` (the active skin and your own, kept in local storage),
`files.rs` (the desktop skins folder) and `dialog.rs` (Appearance).

A skin is 12 colours (`bg`, `surface`, `ink`, `muted`, `faint`, `line`,
`hover`, `accent`, `accent-ink`, `good`, `bad`, `warn`), a corner `radius`, a
`font` and a `layout`: `ribbon` (the Office-style layout below) or `floating`. Everything else the stylesheet uses (hover and pressed
greys, tints, rings, shadows, a text-safe accent, text on success and error
colours) is derived from them in `Skin::css`, so any set of tokens makes a
complete interface. Style new UI with the custom properties in `studio.css`,
never a literal colour; slide content is the exception. Classic is the default,
for new and existing users. The `:root` block at the top of `studio.css` is
Classic's, so the first paint is right; `cargo test -p scormcraft-studio
print_classic_css -- --ignored --nocapture` prints it again if a token changes
(a test fails until they match). The applied stylesheet and layout are also
cached in local storage (`scormcraft.skin.css`) and painted by the script in
`index.html` (`store::PRELOAD_JS`, which a test keeps identical) before the
studio loads, so there is no flash. The web studio's CSP forbids `eval`, so
storage goes through `page::storage_get` and `storage_set`.

### The ribbon layout

Skins with `layout: ribbon` (Classic and High Contrast) get an Office-style
editor; `floating` skins keep the toolbar and panels that float over the canvas.
The editor's root gets the class `office`, and every rule for the new layout in
`studio.css` (the block after "Classic ribbon layout") is scoped to it or to a
class only it uses; a test (`skin::tests`) fails if one isn't. Code is in
`apps/studio/src/editor/ribbon/`:

- `commands.rs` is the ribbon as data: `Cmd` (every command), `TABS` (Home,
  Insert, Slides, Format, Design, Transitions, Animations, View, Help), each tab's
  groups and the large/small buttons and menus in them. Format only shows while
  something is selected. Design, Transitions and Format reuse the existing
  groups of controls. Tests keep it honest: every command has a button, every
  button names a listed command, and `tab_after` is the arrow-key logic.
- `office.rs` draws it and runs it: the title bar with the quick-access bar, the
  File button (opens the backstage), the tab strip (a `tablist`; arrows, Home and
  End move between tabs), the ribbon body, the strip of open views (Story View,
  the slide, and the device toggles) and the docked side panel (`Dock`). `run`
  has one arm per `Cmd` and no catch-all, so a new command needs a behaviour.
- To add a ribbon button: add a `Cmd`, its arm in `run`, a `Btn` in a group in
  `commands.rs` (and the command to `Cmd::every`); the tests then check it.
- The dock holds the same components as the floating layouts (Triggers, the
  Format pane as Properties, Animations, Review) in a different container; in this
  layout `ui.triggers_pane` and `ui.format_pane` mean "this section is open" and
  start open.
- The ribbon never scrolls sideways. `gallery.rs` has the two pieces that keep
  it so. A `Gallery` shows a fixed window (one or two rows) of its items with
  small up and down buttons and a "more" button that opens every item in a
  panel (Escape closes it and returns focus); the window logic (`window`,
  `scrolled`, `reveal`) is plain functions with tests. `Group` is a `FoldGroup`:
  each group reports its open width, and `plan` folds groups from the right,
  Office-style, until the rest fit, so a folded group is one button (its icon,
  from `group_icon`, and its name) that opens its controls in a panel. The
  captions never go away. The theme library, colourway and transition galleries
  use `Gallery`; the theme tiles open the full cards (with Apply) in the panel.
- Theme colours are stored as `var(--pd-<name>)` (themes, theme packs and
  exported courses use them, so the name stays), but the editor never shows
  that: `inspector/fields.rs` shows "Theme text" and the colour it resolves to.
- Buttons are named with a tip that contains the visible label, so the accessible
  name matches what is seen.

A `.scormskin` file is JSON, at most 16 KB:

```json
{
  "format": "scormskin", "version": 1,
  "name": "Brick", "blurb": "Warm and red.",
  "layout": "ribbon",
  "tokens": { "bg": "#e3e5e8", "accent": "#c0392b", "accent-ink": "#ffffff",
              "radius": "4px", "font": "Inter, system-ui, sans-serif" }
}
```

`parse` checks every value and falls back to Classic's for any that fails,
saying so: colours are `#rgb`, `#rrggbb`, `rgb()` or `rgba()` (alpha is
dropped); `radius` is a whole number of px from 0 to 24; `font` is at most
eight comma-separated families, each a generic keyword or a name of letters,
digits, spaces, hyphens and underscores (quoted or not), with nothing else, so no
`url()`, `@import`, `;`, `{`, `\` or expressions can reach the stylesheet.
Names are cut at 40 characters, blurbs at 160, unknown keys are ignored, and
`dark` is worked out from the background rather than believed. Text contrast
of the tokens is checked and the dialog warns below 4.5:1 (the built-ins all
pass, High Contrast at 7:1).

## Mac app

The same studio also builds as a native Mac app: a window of its own with the
SCORMCraft server running inside it, in-process (no network port), its data in
`~/Library/Application Support/SCORMCraft` (`SCORMCRAFT_DATA_DIR` to change it; the folder is made readable by its owner only, `0700` with files `0600`, on every start unless a folder you chose is owned by someone else):

```sh
PATH=$HOME/.cargo/bin:$PATH cargo run -p scormcraft-studio --no-default-features --features desktop
apps/studio/macos/bundle.sh [--universal] [--with-voice] [--dmg] [--install]   # target/mac/SCORMCraft.app
```

There is no sign-in in the Mac app: one person on one computer, so it opens
straight to your courses. On first start it makes a local profile ("My courses");
if the database already holds one user (say, migrated data) it uses that user, and
if it holds several it uses the one with the most courses, never preferring an
account whose email ends in `.local` or `.invalid` over a real one (nothing is
deleted or changed). Accounts, organisations, teams and invitations
belong to the self-hosted server (`scormcraft-server`), which still requires
sign-in, and the web studio it serves.

The bundle carries the player its exports ship; `--with-voice` adds the
speech model, which the app otherwise offers to download (see
[Voices](#voices));
`--install` copies it to `/Applications`; `--universal` makes one app for
Apple silicon and Intel, as releases are. For Intel it carries Microsoft's own
ONNX Runtime 1.23.2 in `Contents/Frameworks`, the last one made for it (it needs
macOS 13.4; the rest of the app needs 12.3). Outside the app, set `ORT_DYLIB_PATH` to
that library to use the voices on an Intel Mac. The app is
signed ad hoc, for this Mac. How the two builds share their code is in
[decision 0006](decisions/0006-mac-app.md). The app is tested end to end
by `e2e/desktop` (`python3 e2e/desktop/test_app.py`, after a debug build), which
drives it through a script bridge that only development builds have.

## Voices

Generated voiceover uses the [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M) speech model (Apache-2.0), run by
`crates/tts` on the author's own computer. In the desktop app, **Download voices** (in the Voiceover panel and in
File > Settings) puts it in the app's data folder, under `models/kokoro`. For a server or `scormcraft narrate`, run
`scormcraft voices <folder>` and set `SCORMCRAFT_KOKORO_DIR` to that folder.

About 360 MB is fetched, and only when someone asks: the model and its voices from Hugging Face, and the English
pronunciation dictionaries ([misaki](https://github.com/hexgrad/misaki), Apache-2.0) from GitHub, each from a fixed
commit. `crates/tts/src/download.tsv` lists every file with its size and SHA-256; a file that doesn't match is thrown away.
A download that breaks off carries on from where it was.

English needs nothing else. The Spanish, French, Hindi, Italian and Brazilian Portuguese voices also need the
`espeak-ng` program (`brew install espeak-ng`, `apt install espeak-ng`, or its Windows installer) and are listed once it is
found. SCORMCraft doesn't ship it, because its licence (GPL) differs from ours.

### Subtitles from a recording

**Make subtitles from the recording** (in the Voiceover panel, and for a video in its settings) uses
[Whisper](https://github.com/openai/whisper) (`crates/tts/src/whisper.rs`), in the format ONNX Runtime reads. Like the
voices, it is fetched only when someone asks, and every file is checked. There are two sizes, both under the Apache-2.0 licence:

| | Download | On an 8 GB Mac, 29 s of English | Words |
|---|---|---|---|
| whisper-base | 73 MB | about 3 s | right in clear English; several wrong in our Spanish and German tests |
| whisper-small | 224 MB | about 24 s | one or two wrong in each of the same Spanish and German tests |

In the desktop app they go under `models/whisper` in the data folder. For a server, run `scormcraft listener <folder>`
(`--quick` for the small one) and set `SCORMCRAFT_WHISPER_DIR` to that folder. The studio sends the recording to its server 30 seconds
at a time; the server keeps nothing, and lets go of the model after two minutes without use, since it takes 1 to 3 GB of
memory. To try a model from the command line:
`cargo run --release -p scormcraft-tts --example listen -- <folder> <16 kHz mono .wav> [language]`.

## Updates

The desktop app updates itself. A few seconds after it starts, and then once a day while it is open, it asks
`https://github.com/jasonsutter87/scormcraft/releases/latest/download/latest.json` whether a newer version exists. If one
does, it downloads it in the background and shows "SCORMCraft X.Y.Z is ready, Restart to update", with the release notes
under "What's new" and a "Later" button. Nothing is installed until you press Restart.

- **Safe:** every release is signed with an Ed25519 key. The app checks the size, the SHA-256 and the signature of the
  update file, and the signature of `latest.json`, against the public key built into the app, and refuses anything that
  doesn't match. It only downloads from this project's GitHub releases.
- **Private:** the only requests are the GET of `latest.json` (and its signature) and of the update file. Nothing about you
  or your courses is sent, and there is no analytics.
- **Yours to control:** the **Updates** menu in the header has "Check for updates..." and "Check for updates
  automatically" (on by default). Turn it off and the app never checks by itself.
- **Per system:** the Mac app replaces itself (the old copy is kept until the new one has started); if it runs from a
  disk image or a folder you can't write to, it offers the download instead. Windows runs the new installer when you press
  Restart, of the kind you installed with (`.msi` or setup `.exe`). The portable Windows `.zip` tells you a new version is
  available and links to the download page; unpack it over the old folder. A Linux AppImage replaces itself, after checking our signature; AppImage managers that update it instead take the file from the GitHub release, without that check. A `.deb` or `.rpm` install is left to your package manager: the app tells you a new
  version is available and links to the download page.

How releases are signed, and how to rotate the key, is in [CONTRIBUTING.md](../CONTRIBUTING.md#signing-updates).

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

**On a self-hosted server: live training.** A trainer leads a class through a
course that is shared by link ([live-training.md](live-training.md)). The rules
are in `crates/session`, the connections in `apps/server/src/session.rs`, and
the player's side in `crates/player-ui/src/live.rs`. Learners' pages are at
`/play/{code}/`, the trainer's at `/play/{token}/`, and the address is all that
says who someone is.

**On a self-hosted server: sharing by link.** File > Export puts a course at
`/play/{token}/` for anyone who has the address (`apps/server/src/publish.rs`).
The page shows one saved revision, which is kept as long as it is published.
Courses may hold scripts, and the page is on the studio's address, so it is
sent with a `sandbox` policy that has no `allow-same-origin`: it has no
cookies, storage or access to the API. Never add `allow-same-origin` there.
The server reads the player once: restart it after rebuilding the player.

## CLI

```sh
cargo run -p scormcraft-cli -- validate course.json
cargo run -p scormcraft-cli -- video course-folder -o course.mp4 --size 720 --captions burnt
```

`video` plays the course in a Chromium browser on this computer and records it
to an MP4. It needs a built player (`SCORMCRAFT_PLAYER_DIR`, or the installed
app). How it works is at the top of `apps/cli/src/video/mod.rs`; in short, the
real player runs with a clock that only the recorder moves, so no frame is
dropped however slow the computer is. Its end-to-end test is skipped when there
is no browser or no built player.

`--answers right|wrong` has the questions answered and the score shown, and
`--pick <id>=<id>` takes one choice of a question or one way on from a slide;
`video <course> --choices` lists the ids. `answers.rs` works out beforehand what
to press and when, and `clock.js` presses it in the player as a learner would.

## API

The API is versioned in the path: everything lives under `/api/v1`, and a
breaking change will ship as `/api/v2` beside it. The machine-readable
description is [`apps/server/openapi.json`](../apps/server/openapi.json), also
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
| GET, POST | `/tenants/{t}/assets` | list (paged), upload (raw body, `Content-Type`, `?name=`) |
| GET, DELETE | `/tenants/{t}/assets/{a}` | metadata, delete |
| GET | `/tenants/{t}/assets/{a}/content` | the file (cached as immutable: an id names one upload) |
| GET | `/tenants/{t}/media/{file}` | the same file by its course-relative path `media/{file}` (`no-cache`, revalidated by `ETag`) |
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

A failed import is a `422 invalid` that also carries `notes`: what the importer
changed before giving up, which usually explains the issues.

## Development

The studio builds three ways: for the browser (WebAssembly), as the Mac app
(`--features desktop`), and natively for its tests. Check all three:

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
cargo clippy -p scormcraft-studio --no-default-features --features desktop --all-targets
PATH=$HOME/.cargo/bin:$PATH cargo build -p scormcraft-studio -p scormcraft-player-web --target wasm32-unknown-unknown
```

Before changing the course JSON, the SQL schema or the player's resume
state, read "Long-lived formats" in [ARCHITECTURE.md](../ARCHITECTURE.md).

## A simple LMS to try SCORM packages in

`sdk/embed` runs courses in other web apps: `npm test` there tests its SCORM API,
and `e2e/tests/embed.spec.ts` the whole of it.

`e2e/lms` is a small LMS with one learner. It holds a course to the SCORM 1.2
and 2004 rules: a value or a call the standard doesn't allow is refused and
listed. `e2e/tests/scorm.spec.ts` plays exported courses in it. To try a package
in your own browser:

    node e2e/lms/run.mjs course-scorm12.zip course-scorm2004.zip

It shows whether a course keeps to the standard, not how a particular LMS
treats it.

### In a real Moodle

`e2e/moodle` runs Moodle 5.3 in Docker (about 4 GB), on this computer only:

    e2e/moodle/up.sh                                          # http://127.0.0.1:8097
    cd e2e && MOODLE=1 npx playwright test tests/moodle.spec.ts
    e2e/moodle/up.sh down

`up.sh` starts from nothing each time, and prints the administrator's password. The tests put SCORM 1.2, SCORM 2004 and
Common Cartridge exports into it and take them as a learner. They also connect
this server to it with LTI, following `docs/lti.md`. Without `MOODLE=1`
they are skipped.

On GitHub, the `LMS` workflow runs these with the other LMS tests before each
release, and on pull requests that touch what an LMS sees.

What Moodle's import of a cartridge does whatever the file says, so nothing in
SCORMCraft can change it:

- **It scores every quiz out of four marks**, so all right answers to three
  questions are 75%. On the quiz's Questions page, change one question's mark
  and change it back: Moodle then counts them again.
- **It hides the feedback and the result.** Turn them on in the quiz's settings,
  under Review options.
- **A module's name becomes its section's description**, and the section is
  called "New section".
- **Points per question are lost**: each counts as one mark.
- **A video in a question** doesn't play in its player; the link under it does.
