# Building courses with an AI assistant (MCP)

`scormcraft mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server.
Connect it to an assistant such as Claude Code or Claude Desktop and you can ask, in
plain words, for a course to be written, imported, changed or exported.

It works on **course folders** on your disk: a `course.json` with its pictures, audio
and video beside it in `media/`. It doesn't start the SCORMCraft app or touch the
courses inside it. When a course is ready, open it in the app with File > Import
course (from `course_package`), or send the export straight to your LMS.

## Set it up

Build the command-line tool:

```sh
cargo build --release --locked -p scormcraft-cli    # target/release/scormcraft
```

**Claude Code:**

```sh
claude mcp add scormcraft -- /path/to/scormcraft mcp
```

**Claude Desktop** (Settings > Developer > Edit Config), in `mcpServers`:

```json
"scormcraft": { "command": "/path/to/scormcraft", "args": ["mcp"] }
```

Exporting needs the course player. With the SCORMCraft app installed on a Mac it is
found on its own; anywhere else, set `SCORMCRAFT_PLAYER_DIR` to a built player
(`cd apps/player-web && dx build --platform web --profile player`), for example by
adding `"env": { "SCORMCRAFT_PLAYER_DIR": "/path/to/player" }` to the config above.

## Tools

| Tool | What it does |
| --- | --- |
| `guide` | How to build slides that validate and look right (`authoring`, from [ai-authoring.md](ai-authoring.md)), and the edit operations (`edits`). |
| `new_ids` | Fresh ids for new scenes, slides and blocks. |
| `course_create` | A new course folder with one scene and one slide. |
| `course_inspect` | An outline: scenes and slides with their ids, and any problems. |
| `course_get` | The JSON of the course, or of one scene, slide or block. |
| `course_edit` | Apply a list of edit operations, the same ones the studio uses. All or nothing: if one fails or the result doesn't validate, nothing is saved. |
| `course_validate` | Check a course. |
| `course_import` | Storyline `.story`, PowerPoint `.pptx`, a SCORM zip or a SCORMCraft `.json`, into a new course folder, with a list of anything that didn't carry over. |
| `course_export` | A zip for an LMS (`scorm12`, `scorm2004`, `xapi`) or a website (`web`). |
| `course_package` | One zip the app opens with File > Import course. |

## Try it

> Import ~/Downloads/onboarding.story into ~/Courses/onboarding, add a three-question
> quiz at the end, and export it for SCORM 2004.

## Safety

The server reads and writes only the paths it is given. It won't replace an existing
file unless asked (`overwrite: true`); a course is saved in one step and only when it
validates; media is read only from inside the course's own `media/` folder; and
imports have the same size and depth limits as the app's.
