# Podium

White-label courseware authoring: interactive eLearning courses with
quizzes, branching and animation, published to SCORM, xAPI and HTML.
Podium is the Rust successor to the Lectern proof of concept. See
[ARCHITECTURE.md](ARCHITECTURE.md) for the design and the roadmap.

## Status

Phase 1 (foundation) is in place:

- `crates/core`: the course data model and its validation
- `crates/store`: libSQL storage for tenants, users, courses (with full
  revision history) and assets
- `crates/auth`: roles, Argon2id passwords and session tokens
- `apps/server`: the HTTP API
- `crates/lectern-import` and `apps/cli`: Lectern import and validation

The player, studio and publishing crates are placeholders for later phases.

## Running

```sh
cargo run -p podium-server          # serves on 127.0.0.1:8080
```

| Variable | Default | Meaning |
|---|---|---|
| `PODIUM_ADDR` | `127.0.0.1:8080` | listen address |
| `PODIUM_DB` | `podium.db` | SQLite file path, or a `libsql://` URL for a hosted database such as Turso |
| `PODIUM_DB_TOKEN` | none | auth token for a hosted database |
| `PODIUM_MEDIA_DIR` | `media` | where uploaded files are stored |
| `PODIUM_SECURE_COOKIES` | `0` | set to `1` when served over HTTPS |

## CLI

```sh
cargo run -p podium-cli -- validate course.json
cargo run -p podium-cli -- import lectern-course.json -o podium-course.json
```

`import` prints a note for every change it made to turn a Lectern file into a
valid Podium course.

## API

All routes are JSON. Authenticate with `Authorization: Bearer <token>`.
Browsers can use the `podium_session` cookie instead; with the cookie,
requests that change data must also send an `x-podium-csrf` header.

| Method | Path | |
|---|---|---|
| POST | `/api/auth/signup` | create a user and their organisation |
| POST | `/api/auth/login` | start a session |
| POST | `/api/auth/logout` | end the session |
| GET | `/api/me` | current user and their tenants |
| POST | `/api/validate` | check a course without saving it |
| GET, POST | `/api/tenants/{t}/courses` | list, create |
| GET, PUT, DELETE | `/api/tenants/{t}/courses/{c}` | read, save (send the `revision` you edited), delete |
| GET | `/api/tenants/{t}/courses/{c}/revisions[/{n}]` | revision history |
| GET | `/api/tenants/{t}/courses/{c}/slides` | slide index |
| POST | `/api/tenants/{t}/import/lectern` | import a Lectern course file |
| GET, POST | `/api/tenants/{t}/assets` | list, upload (raw body, `Content-Type`, `?name=`) |
| GET, DELETE | `/api/tenants/{t}/assets/{a}` | metadata, delete |
| GET | `/api/tenants/{t}/assets/{a}/content` | the file |
| POST | `/api/tenants/{t}/members` | add an existing user with a role |

Errors share one shape: `{ "error": "<code>", "message": "...", "issues": [...] }`.
A save over a stale revision returns `409` with `currentRevision`.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
```
